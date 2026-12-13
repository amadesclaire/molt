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

impl ColorStop {
    /// The color of the gradient given by `stops` at `offset`, Flutter's
    /// `_sample`.
    ///
    /// Before the first stop it is the first color, after the last stop
    /// the last color. In between it is the colors of the last stop at or
    /// before `offset` and the stop after it, mixed with
    /// [`Color::lerp`]. No stops give [`Color::TRANSPARENT`] (Flutter
    /// requires at least two). The stops should be in order, as Flutter
    /// requires.
    pub fn sample(stops: &[ColorStop], offset: f64) -> Color {
        let (Some(first), Some(last)) = (stops.first(), stops.last()) else {
            return Color::TRANSPARENT;
        };
        if offset <= first.offset {
            return first.color;
        }
        if offset >= last.offset {
            return last.color;
        }
        let Some(index) = stops.iter().rposition(|s| s.offset <= offset) else {
            return first.color;
        };
        let (Some(from), Some(to)) = (stops.get(index), stops.get(index + 1)) else {
            return last.color;
        };
        let span = to.offset - from.offset;
        Color::lerp(from.color, to.color, narrow((offset - from.offset) / span))
    }

    /// Interpolates two stop lists, Flutter's `_interpolateColorsAndStops`.
    ///
    /// The result has a stop at every offset found in either list, in
    /// order and without repeats. Each stop's color is the color of `a` at
    /// that offset and the color of `b` there (see [`sample`](Self::sample))
    /// mixed with [`Color::lerp`] by `t`. For example `[red 0, blue 1]` and
    /// `[green 0, white 0.5, black 1]` at `t = 0.5` give stops at 0, 0.5 and
    /// 1.
    pub fn lerp_stops(a: &[ColorStop], b: &[ColorStop], t: f64) -> Arc<[ColorStop]> {
        let mut offsets: Vec<f64> = a.iter().chain(b).map(|s| s.offset).collect();
        offsets.sort_by(f64::total_cmp);
        offsets.dedup();
        let t = narrow(t);
        offsets
            .into_iter()
            .map(|offset| {
                let color = Color::lerp(Self::sample(a, offset), Self::sample(b, offset), t);
                Self::new(offset, color)
            })
            .collect()
    }
}

/// `stops` with every color's alpha multiplied by `factor` and clamped,
/// Flutter's `Color.lerp(null, color, factor)` on each.
fn scale_stops(stops: &[ColorStop], factor: f64) -> Arc<[ColorStop]> {
    let factor = narrow(factor);
    stops
        .iter()
        .map(|s| ColorStop::new(s.offset, s.color.scale_alpha_clamped(factor)))
        .collect()
}

/// Blends two optional gradient transforms with [`Affine::lerp`], a missing
/// one counting as the identity. Both missing stays missing.
fn lerp_transform(a: Option<Affine>, b: Option<Affine>, t: f64) -> Option<Affine> {
    match (a, b) {
        (None, None) => None,
        _ => Some(Affine::lerp(
            a.unwrap_or(Affine::IDENTITY),
            b.unwrap_or(Affine::IDENTITY),
            t,
        )),
    }
}

/// Flutter's `lerpDouble`: `a * (1 - t) + b * t`.
fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a * (1.0 - t) + b * t
}

/// Narrows an interpolation factor for [`Color::lerp`], which takes `f32`.
fn narrow(t: f64) -> f32 {
    // Factors are small numbers, where f32 is precise enough for color.
    #[allow(clippy::cast_possible_truncation)]
    let narrow = t as f32;
    narrow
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

    /// Interpolates two gradients, following the rules of Flutter's
    /// `Gradient.lerp` for the alignment-based gradients (see
    /// [`GradientSpec::lerp`]) applied to points and radii.
    ///
    /// Flutter's `ui.Gradient` has no lerp of its own. Two gradients of the
    /// same kind blend their geometry and merge their stops (see
    /// [`ColorStop::lerp_stops`]). The tile mode switches at `t = 0.5`. A
    /// radial radius and focal radius stop at zero. A missing focal point
    /// counts as the gradient's own center (where it is drawn), and stays
    /// missing when both are missing. Sweep angles are interpolated without
    /// clamping, since `ui.Gradient.sweep` allows any angle. Transforms are
    /// blended with [`Affine::lerp`], a missing one counting as the
    /// identity.
    ///
    /// Gradients of different kinds are not blended: below `t = 0.5`, `a`
    /// fades out ([`scale`](Self::scale)d by `1 - 2t`), and from there on
    /// `b` fades in (scaled by `2t - 1`), as Flutter does.
    pub fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        let stops = || ColorStop::lerp_stops(a.stops(), b.stops(), t);
        let tile_mode = if t < 0.5 { a.tile_mode() } else { b.tile_mode() };
        let transform = lerp_transform(a.transform(), b.transform(), t);
        match (a, b) {
            (Self::Linear { from: fa, to: ta, .. }, Self::Linear { from: fb, to: tb, .. }) => Self::Linear {
                from: Offset::lerp(*fa, *fb, t),
                to: Offset::lerp(*ta, *tb, t),
                stops: stops(),
                tile_mode,
                transform,
            },
            (
                Self::Radial {
                    center: ca,
                    radius: ra,
                    focal: fa,
                    focal_radius: fra,
                    ..
                },
                Self::Radial {
                    center: cb,
                    radius: rb,
                    focal: fb,
                    focal_radius: frb,
                    ..
                },
            ) => Self::Radial {
                center: Offset::lerp(*ca, *cb, t),
                radius: lerp(*ra, *rb, t).max(0.0),
                focal: match (fa, fb) {
                    (None, None) => None,
                    _ => Some(Offset::lerp(fa.unwrap_or(*ca), fb.unwrap_or(*cb), t)),
                },
                focal_radius: lerp(*fra, *frb, t).max(0.0),
                stops: stops(),
                tile_mode,
                transform,
            },
            (
                Self::Sweep {
                    center: ca,
                    start_angle: sa,
                    end_angle: ea,
                    ..
                },
                Self::Sweep {
                    center: cb,
                    start_angle: sb,
                    end_angle: eb,
                    ..
                },
            ) => Self::Sweep {
                center: Offset::lerp(*ca, *cb, t),
                start_angle: lerp(*sa, *sb, t),
                end_angle: lerp(*ea, *eb, t),
                stops: stops(),
                tile_mode,
                transform,
            },
            _ if t < 0.5 => a.scale(1.0 - t * 2.0),
            _ => b.scale((t - 0.5) * 2.0),
        }
    }

    /// This gradient with every stop color's alpha multiplied by `factor`
    /// and clamped to `0.0..=1.0`, as Flutter's `Gradient.scale` does. The
    /// geometry, offsets, tile mode and transform stay.
    #[must_use]
    pub fn scale(&self, factor: f64) -> Self {
        let mut out = self.clone();
        let scaled = scale_stops(self.stops(), factor);
        match &mut out {
            Self::Linear { stops, .. } | Self::Radial { stops, .. } | Self::Sweep { stops, .. } => {
                *stops = scaled;
            }
        }
        out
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

    /// The extra transform of the resolved gradient, if any.
    pub fn transform(&self) -> Option<Affine> {
        match self {
            Self::Linear { transform, .. }
            | Self::Radial { transform, .. }
            | Self::Sweep { transform, .. } => *transform,
        }
    }

    /// Interpolates two gradients, Flutter's `Gradient.lerp`.
    ///
    /// Two gradients of the same kind are blended as Flutter's
    /// `LinearGradient.lerp`, `RadialGradient.lerp` and
    /// `SweepGradient.lerp` do:
    ///
    /// - stops: merged with [`ColorStop::lerp_stops`]
    /// - alignments: [`Alignment::lerp`]
    /// - linear: `begin` and `end` blended
    /// - radial: `center` blended, `radius` and `focal_radius` blended and
    ///   kept at or above zero, and `focal` blended where a missing focal
    ///   counts as `Alignment(0, 0)` (Flutter's `AlignmentGeometry.lerp`
    ///   with `null`); both missing stays missing
    /// - sweep: `center` blended, `start_angle` and `end_angle` blended and
    ///   kept at or above zero
    /// - tile mode: `a`'s below `t = 0.5`, `b`'s from there on
    ///
    /// Flutter drops the transform (the result has none). Here the
    /// transforms are blended with [`Affine::lerp`], a missing one counting
    /// as the identity, so a transformed gradient does not jump at the
    /// start of an animation.
    ///
    /// Gradients of different kinds are not blended: below `t = 0.5`, `a`
    /// fades out ([`scale`](Self::scale)d by `1 - 2t`), and from there on
    /// `b` fades in (scaled by `2t - 1`).
    ///
    /// As in Flutter, `t = 0` and `t = 1` are not special: the stops are
    /// merged there too, with colors equal to `a`'s or `b`'s gradient at
    /// each stop.
    pub fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        let stops = || ColorStop::lerp_stops(a.stops(), b.stops(), t);
        let tile_mode = if t < 0.5 { a.tile_mode() } else { b.tile_mode() };
        let transform = lerp_transform(a.transform(), b.transform(), t);
        match (a, b) {
            (
                Self::Linear {
                    begin: ba, end: ea, ..
                },
                Self::Linear {
                    begin: bb, end: eb, ..
                },
            ) => Self::Linear {
                begin: Alignment::lerp(*ba, *bb, t),
                end: Alignment::lerp(*ea, *eb, t),
                stops: stops(),
                tile_mode,
                transform,
            },
            (
                Self::Radial {
                    center: ca,
                    radius: ra,
                    focal: fa,
                    focal_radius: fra,
                    ..
                },
                Self::Radial {
                    center: cb,
                    radius: rb,
                    focal: fb,
                    focal_radius: frb,
                    ..
                },
            ) => Self::Radial {
                center: Alignment::lerp(*ca, *cb, t),
                radius: lerp(*ra, *rb, t).max(0.0),
                focal: match (fa, fb) {
                    (None, None) => None,
                    _ => Some(Alignment::lerp(
                        fa.unwrap_or(Alignment::CENTER),
                        fb.unwrap_or(Alignment::CENTER),
                        t,
                    )),
                },
                focal_radius: lerp(*fra, *frb, t).max(0.0),
                stops: stops(),
                tile_mode,
                transform,
            },
            (
                Self::Sweep {
                    center: ca,
                    start_angle: sa,
                    end_angle: ea,
                    ..
                },
                Self::Sweep {
                    center: cb,
                    start_angle: sb,
                    end_angle: eb,
                    ..
                },
            ) => Self::Sweep {
                center: Alignment::lerp(*ca, *cb, t),
                start_angle: lerp(*sa, *sb, t).max(0.0),
                end_angle: lerp(*ea, *eb, t).max(0.0),
                stops: stops(),
                tile_mode,
                transform,
            },
            _ if t < 0.5 => a.scale(1.0 - t * 2.0),
            _ => b.scale((t - 0.5) * 2.0),
        }
    }

    /// This gradient with every stop color's alpha multiplied by `factor`
    /// and clamped to `0.0..=1.0`, Flutter's `Gradient.scale`. The
    /// geometry, offsets, tile mode and transform stay.
    #[must_use]
    pub fn scale(&self, factor: f64) -> Self {
        let scaled = scale_stops(self.stops(), factor);
        self.clone().with_stops(scaled)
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

    fn rgba(c: Color) -> [f32; 4] {
        [c.r, c.g, c.b, c.a]
    }

    fn stop_values(stops: &[ColorStop]) -> Vec<(f64, [f32; 4])> {
        stops.iter().map(|s| (s.offset, rgba(s.color))).collect()
    }

    #[test]
    fn sample_matches_flutter() {
        let stops = [
            ColorStop::new(0.25, Color::RED),
            ColorStop::new(0.75, Color::BLUE),
        ];
        assert_eq!(ColorStop::sample(&stops, 0.0), Color::RED);
        assert_eq!(ColorStop::sample(&stops, 0.25), Color::RED);
        assert_eq!(rgba(ColorStop::sample(&stops, 0.5)), [0.5, 0.0, 0.5, 1.0]);
        assert_eq!(ColorStop::sample(&stops, 0.75), Color::BLUE);
        assert_eq!(ColorStop::sample(&stops, 2.0), Color::BLUE);
        assert_eq!(ColorStop::sample(&[], 0.5), Color::TRANSPARENT);
        // A hard edge: at the shared offset the later pair wins.
        let hard = [
            ColorStop::new(0.0, Color::RED),
            ColorStop::new(0.5, Color::RED),
            ColorStop::new(0.5, Color::BLUE),
            ColorStop::new(1.0, Color::BLUE),
        ];
        assert_eq!(ColorStop::sample(&hard, 0.5), Color::BLUE);
        assert_eq!(ColorStop::sample(&hard, 0.49), Color::RED);
    }

    #[test]
    fn lerp_stops_merges_offsets() {
        let a = [
            ColorStop::new(0.0, Color::RED),
            ColorStop::new(0.5, Color::BLUE),
            ColorStop::new(1.0, Color::GREEN),
        ];
        let b = [
            ColorStop::new(0.0, Color::GREEN),
            ColorStop::new(0.25, Color::WHITE),
            ColorStop::new(0.75, Color::BLACK),
        ];
        // Offsets from both lists, in order: 0, 0.25, 0.5, 0.75, 1.
        // a at 0.25 is red-blue halfway; b at 0.5 is white-black halfway;
        // a at 0.75 is blue-green halfway; b at 1 is past its end, black.
        assert_eq!(
            stop_values(&ColorStop::lerp_stops(&a, &b, 0.5)),
            vec![
                (0.0, [0.5, 0.5, 0.0, 1.0]),
                (0.25, [0.75, 0.5, 0.75, 1.0]),
                (0.5, [0.25, 0.25, 0.75, 1.0]),
                (0.75, [0.0, 0.25, 0.25, 1.0]),
                (1.0, [0.0, 0.5, 0.0, 1.0]),
            ]
        );
        // At t = 0 the merged stops trace `a` exactly.
        assert_eq!(
            stop_values(&ColorStop::lerp_stops(&a, &b, 0.0)),
            vec![
                (0.0, [1.0, 0.0, 0.0, 1.0]),
                (0.25, [0.5, 0.0, 0.5, 1.0]),
                (0.5, [0.0, 0.0, 1.0, 1.0]),
                (0.75, [0.0, 0.5, 0.5, 1.0]),
                (1.0, [0.0, 1.0, 0.0, 1.0]),
            ]
        );
        // At t = 1 they trace `b`.
        assert_eq!(
            stop_values(&ColorStop::lerp_stops(&a, &b, 1.0)),
            vec![
                (0.0, [0.0, 1.0, 0.0, 1.0]),
                (0.25, [1.0, 1.0, 1.0, 1.0]),
                (0.5, [0.5, 0.5, 0.5, 1.0]),
                (0.75, [0.0, 0.0, 0.0, 1.0]),
                (1.0, [0.0, 0.0, 0.0, 1.0]),
            ]
        );
        // Repeated offsets collapse to one stop.
        assert_eq!(ColorStop::lerp_stops(&a, &a, 0.5).len(), 3);
    }

    #[test]
    fn linear_spec_lerp() {
        let a = GradientSpec::linear(
            Alignment::TOP_LEFT,
            Alignment::BOTTOM_RIGHT,
            &[Color::RED, Color::BLUE],
        );
        let b = GradientSpec::linear(
            Alignment::CENTER_LEFT,
            Alignment::CENTER_RIGHT,
            &[Color::GREEN, Color::BLACK],
        )
        .with_stops(vec![
            ColorStop::new(0.0, Color::GREEN),
            ColorStop::new(0.5, Color::WHITE),
            ColorStop::new(1.0, Color::BLACK),
        ])
        .with_tile_mode(TileMode::Mirror);
        let GradientSpec::Linear {
            begin,
            end,
            stops,
            tile_mode,
            transform,
        } = GradientSpec::lerp(&a, &b, 0.5)
        else {
            panic!("expected linear");
        };
        assert_eq!(begin, Alignment::new(-1.0, -0.5));
        assert_eq!(end, Alignment::new(1.0, 0.5));
        assert_eq!(
            stop_values(&stops),
            vec![
                (0.0, [0.5, 0.5, 0.0, 1.0]),
                (0.5, [0.75, 0.5, 0.75, 1.0]),
                (1.0, [0.0, 0.0, 0.5, 1.0]),
            ]
        );
        assert_eq!(tile_mode, TileMode::Mirror);
        assert_eq!(transform, None);
        // Below one half the tile mode is a's.
        assert_eq!(GradientSpec::lerp(&a, &b, 0.25).tile_mode(), TileMode::Clamp);
        // Extrapolating to t = 2 moves the alignments on: 2b - a.
        let GradientSpec::Linear { begin, end, .. } = GradientSpec::lerp(&a, &b, 2.0) else {
            panic!("expected linear");
        };
        assert_eq!(begin, Alignment::new(-1.0, 1.0));
        assert_eq!(end, Alignment::new(1.0, -1.0));
        // A transform on one side is blended from the identity.
        let shifted = b
            .clone()
            .with_transform(Affine::translate(Offset::new(10.0, 0.0)));
        assert_eq!(
            GradientSpec::lerp(&a, &shifted, 0.5).transform(),
            Some(Affine::translate(Offset::new(5.0, 0.0)))
        );
    }

    #[test]
    fn radial_and_sweep_spec_lerp() {
        let a = GradientSpec::radial(Alignment::CENTER, 0.5, &[Color::RED, Color::BLUE]);
        let b = GradientSpec::radial(Alignment::TOP_LEFT, 0.25, &[Color::RED, Color::BLUE])
            .with_focal(Alignment::BOTTOM_RIGHT, 0.2);
        let GradientSpec::Radial {
            center,
            radius,
            focal,
            focal_radius,
            ..
        } = GradientSpec::lerp(&a, &b, 0.5)
        else {
            panic!("expected radial");
        };
        assert_eq!(center, Alignment::new(-0.5, -0.5));
        assert_eq!(radius, 0.375);
        // A missing focal counts as Alignment(0, 0).
        assert_eq!(focal, Some(Alignment::new(0.5, 0.5)));
        assert_eq!(focal_radius, 0.1);
        // Both missing stays missing.
        let GradientSpec::Radial { focal, .. } = GradientSpec::lerp(&a, &a, 0.5) else {
            panic!("expected radial");
        };
        assert_eq!(focal, None);
        // Radii stop at zero: at t = 3 the radius would be -0.25.
        let GradientSpec::Radial {
            radius, focal_radius, ..
        } = GradientSpec::lerp(&b, &a, 3.0)
        else {
            panic!("expected radial");
        };
        assert_eq!((radius, focal_radius), (1.0, 0.0));
        let GradientSpec::Radial { radius, .. } = GradientSpec::lerp(&a, &b, 3.0) else {
            panic!("expected radial");
        };
        assert_eq!(radius, 0.0);

        let a = GradientSpec::sweep(Alignment::CENTER, 0.0, 4.0, &[Color::RED, Color::BLUE]);
        let b = GradientSpec::sweep(Alignment::BOTTOM_CENTER, 1.0, 2.0, &[Color::RED, Color::BLUE]);
        let GradientSpec::Sweep {
            center,
            start_angle,
            end_angle,
            ..
        } = GradientSpec::lerp(&a, &b, 0.5)
        else {
            panic!("expected sweep");
        };
        assert_eq!(
            (center, start_angle, end_angle),
            (Alignment::new(0.0, 0.5), 0.5, 3.0)
        );
        // At t = -1 the start angle would be -1 and is clamped to zero.
        let GradientSpec::Sweep {
            start_angle,
            end_angle,
            ..
        } = GradientSpec::lerp(&a, &b, -1.0)
        else {
            panic!("expected sweep");
        };
        assert_eq!((start_angle, end_angle), (0.0, 6.0));
    }

    #[test]
    fn different_kinds_fade_through_nothing() {
        let a = GradientSpec::linear(
            Alignment::TOP_LEFT,
            Alignment::BOTTOM_RIGHT,
            &[Color::RED, Color::BLUE],
        );
        let b = GradientSpec::radial(Alignment::CENTER, 0.5, &[Color::GREEN, Color::WHITE]);
        // t = 0.25: a scaled by 1 - 0.5.
        let early = GradientSpec::lerp(&a, &b, 0.25);
        assert_eq!(
            early,
            a.clone().with_stops(vec![
                ColorStop::new(0.0, Color::RED.with_alpha(0.5)),
                ColorStop::new(1.0, Color::BLUE.with_alpha(0.5)),
            ])
        );
        // t = 0.5: b fully transparent.
        let middle = GradientSpec::lerp(&a, &b, 0.5);
        assert!(matches!(middle, GradientSpec::Radial { .. }));
        assert!(middle.stops().iter().all(|s| s.color.a == 0.0));
        // t = 0.75: b scaled by 0.5.
        assert_eq!(GradientSpec::lerp(&a, &b, 0.75), b.scale(0.5));
        assert_eq!(GradientSpec::lerp(&a, &b, 1.0), b);
        assert_eq!(GradientSpec::lerp(&a, &b, 0.0), a);
    }

    #[test]
    fn gradient_lerp() {
        let stops = ColorStop::evenly_spaced(&[Color::RED, Color::BLUE]);
        let a = Gradient::linear(
            Offset::ZERO,
            Offset::new(10.0, 0.0),
            Arc::clone(&stops),
            TileMode::Clamp,
        );
        let b = Gradient::linear(
            Offset::new(0.0, 10.0),
            Offset::new(30.0, 10.0),
            Arc::clone(&stops),
            TileMode::Repeated,
        );
        assert_eq!(
            Gradient::lerp(&a, &b, 0.5),
            Gradient::linear(
                Offset::new(0.0, 5.0),
                Offset::new(20.0, 5.0),
                Arc::clone(&stops),
                TileMode::Repeated
            )
        );
        // A missing focal point is the gradient's own center.
        let ra = Gradient::radial(Offset::new(10.0, 10.0), 10.0, Arc::clone(&stops), TileMode::Clamp);
        let rb = Gradient::radial(Offset::new(30.0, 10.0), 20.0, Arc::clone(&stops), TileMode::Clamp)
            .with_focal(Offset::new(40.0, 20.0), 4.0);
        let Gradient::Radial {
            center,
            radius,
            focal,
            focal_radius,
            ..
        } = Gradient::lerp(&ra, &rb, 0.5)
        else {
            panic!("expected radial");
        };
        assert_eq!(center, Offset::new(20.0, 10.0));
        assert_eq!(radius, 15.0);
        assert_eq!(focal, Some(Offset::new(25.0, 15.0)));
        assert_eq!(focal_radius, 2.0);
        // Different kinds fade.
        assert_eq!(Gradient::lerp(&a, &ra, 0.25), a.scale(0.5));
        assert_eq!(Gradient::lerp(&a, &ra, 0.75), ra.scale(0.5));
    }

    #[test]
    fn scale_keeps_geometry() {
        let spec = GradientSpec::linear(Alignment::TOP_LEFT, Alignment::BOTTOM_RIGHT, &[Color::RED])
            .with_transform(Affine::scale(2.0, 2.0));
        let half = spec.scale(0.5);
        assert_eq!(half.transform(), Some(Affine::scale(2.0, 2.0)));
        assert_eq!(
            &**half.stops(),
            &[ColorStop::new(0.0, Color::RED.with_alpha(0.5))]
        );
        assert_eq!(spec.scale(3.0).stops()[0].color.a, 1.0);
        assert_eq!(spec.scale(-1.0).stops()[0].color.a, 0.0);
    }

    #[test]
    fn shader_from_gradient() {
        let g = Gradient::sweep_full(Offset::ZERO, ColorStop::evenly_spaced(&[Color::RED]));
        assert_eq!(Shader::from(g.clone()), Shader::Gradient(g));
    }
}
