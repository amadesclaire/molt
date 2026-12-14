//! Plays a [`molt_paint::DisplayList`] into a [`vello::Scene`].
//!
//! [`encode`] and [`SceneEncoder::encode`] walk the list's ops and emit the
//! matching vello fills, strokes, glyph runs and layers. The conversion
//! helpers ([`to_kurbo_affine`], [`to_kurbo_rect`], [`to_kurbo_rrect`],
//! [`to_bez_path`], [`to_peniko_color`]) are public for callers that build
//! parts of a scene by hand.
//!
//! # State handling
//!
//! The encoder keeps a stack of frames, each holding a transform and the
//! number of vello layers the frame opened:
//!
//! - `Save` pushes a frame with a copy of the current transform.
//! - `Transform(t)` sets the top transform to `top * t`, so `t` applies to
//!   later coordinates first, as in Flutter.
//! - Each clip pushes a vello clip layer with the current transform and
//!   counts it in the top frame.
//! - `SaveLayer` pushes a frame and then an alpha layer counted in that new
//!   frame. The layer is clipped to `bounds` when given.
//! - `Restore` pops the layers its frame opened, then the frame. A `Restore`
//!   with only the base frame left is ignored.
//! - Clips made at the base frame stay open until the end of the list.
//!
//! At the end of a list every layer still open is popped, so the scene's
//! layer stack is balanced whatever the list contains. A nested list
//! (`DrawDisplayList`) is played the same way with its own frame stack,
//! starting from the current transform, so an unbalanced nested list cannot
//! change the outer state.
//!
//! # Paint mapping
//!
//! - Fills use the nonzero fill rule, except paths, which use their
//!   [`PathFillType`] for both drawing and clipping.
//! - Strokes use the paint's width, cap, join and miter limit (Flutter's
//!   defaults are butt caps and miter joins with a limit of 4). A stroke
//!   width of zero or less is a hairline, drawn one device pixel wide: the
//!   width is divided by the current transform's scale, estimated as
//!   `sqrt(|determinant|)`.
//! - Lines are always stroked, whatever the paint style.
//! - A [`Gradient`] shader becomes a [`peniko::Gradient`] brush (see
//!   [`to_peniko_gradient`]) with the gradient's transform as the brush
//!   transform. The paint color's alpha scales it.
//! - A blend mode other than [`BlendMode::SrcOver`] wraps the draw in a
//!   vello layer with that blend (see [`to_peniko_blend`]), clipped to the
//!   shape's bounding box. Modes that change the destination where the
//!   source is transparent (clear, src, src-in, dst-in, src-out, dst-atop,
//!   modulate) are rewritten for single draws as one or two passes that
//!   leave the destination alone outside the shape, because vello would
//!   apply them to the whole tile around the shape. Clear, src and dst-in
//!   are exact. Src-in, src-out and dst-atop draw the opaque source and
//!   then scale by its alpha: exact for opaque sources and inside the shape
//!   for translucent ones, off by at most a quarter of `1 - alpha` on
//!   anti-aliased edges. Modulate does the same with multiply and is exact
//!   over opaque and transparent backdrops; over a translucent backdrop its
//!   color comes out too light (alpha stays exact). Images count as opaque
//!   in these rewrites. See `passes` in the source for the formulas. A
//!   `SaveLayer` uses the mode as it is (modulate as multiply, which only
//!   matches where both are opaque), which matches Flutter's `saveLayer` inside
//!   the layer's bounds (vello may also clear outside bounds in tiles the
//!   bounds edge crosses). vello blends a layer with the content of the
//!   enclosing layer, and a clip is a layer, so a blend inside a clip sees
//!   only what was drawn inside that clip
//!   ([vello#1198](https://github.com/linebender/vello/issues/1198)).
//! - [`Paint::mask_blur_sigma`] on a fill is drawn with
//!   [`Scene::draw_blurred_rounded_rect_in`], vello's only blur: exact for
//!   rectangles, rounded rectangles with one circular radius, and circles.
//!   Rounded rectangles with mixed or elliptical corners use the average
//!   radius, and ovals that are not circles become a blurred stadium
//!   (radius half the shorter side). A path that is a rectangle, rounded
//!   rectangle or oval ([`Path::as_rect`], [`Path::as_rrect`],
//!   [`Path::as_oval`]) and a full-turn arc are blurred as that shape.
//!   Other paths, partial arcs and `DRRect`s become their blurred bounding
//!   box. The blur is drawn with the paint color, or with
//!   the average stop color of a gradient shader. Blurred strokes, lines,
//!   glyphs and images are drawn sharp.
//! - Glyph runs take the paint's brush (color with its alpha, or a
//!   gradient in canvas coordinates), blend mode (the same layer passes as
//!   shapes, clipped to the run's ink bounds) and stroke style (outlined
//!   text, drawn unhinted). Color glyphs (COLR and bitmap emoji) use the
//!   brush only as their foreground color, as vello does; give them a
//!   solid color. Mask blur on glyphs is ignored, see above.
//! - Images are drawn with an image brush, built once per
//!   [`Image::id`] and cached in the [`SceneEncoder`]. Pixels are RGBA8
//!   with straight alpha. [`FilterQuality::None`] samples the nearest
//!   pixel, `Low` and `Medium` sample bilinearly and `High` bicubically.
//!   The paint color's alpha scales the image.
//! - [`DrawOp::DrawPaint`] fills a rectangle far larger than any surface in
//!   device space, so only the clips limit it. A gradient keeps its local
//!   coordinates.
//! - [`DrawOp::DrawShadow`] draws each layer of
//!   [`molt_paint::shadow_layers`] blurred in the path's shape when the path
//!   is a rectangle, rounded rectangle or oval, with the same rules as a
//!   blurred fill (circles and uniform radii exact, mixed radii averaged,
//!   other ovals as a stadium), and as the blurred bounding box for any
//!   other path. No cheap better fallback exists with vello's one blur
//!   primitive: stacking translucent grown fills bands visibly.
//! - [`Paint::anti_alias`] is ignored. vello always anti-aliases and cannot
//!   turn it off per shape.

use std::collections::HashMap;
use std::f64::consts::TAU;
use std::sync::Arc;

use molt_core::{Affine, Color, RRect, Rect};
use molt_paint::{
    BlendMode, DisplayList, DrawOp, FilterQuality, FontBlob, GlyphRun, Gradient, Image, Paint, Path, PathEl,
    PathFillType, Shader, StrokeCap, StrokeJoin, TileMode, shadow_layers,
};
use vello::Scene;
use vello::kurbo::{self, BezPath, Cap, Ellipse, Join, Line, Point, RoundedRect, Shape, Stroke};
use vello::peniko::{
    self, Blob, Brush, Compose, Extend, Fill, FontData, ImageAlphaType, ImageBrush, ImageData, ImageFormat,
    ImageQuality, ImageSampler, InterpolationAlphaSpace, Mix,
};

/// Half the side of the clip used for a `SaveLayer` without bounds, in
/// device pixels. Far larger than any real surface, small enough that `f32`
/// coordinates stay exact to well under a pixel.
const UNBOUNDED_LAYER_EXTENT: f64 = 1.0e6;

/// Converts a molt [`Affine`] to a [`kurbo::Affine`].
///
/// Both use the coefficient order `[a, b, c, d, e, f]`, mapping
/// `(x, y)` to `(a*x + c*y + e, b*x + d*y + f)`.
pub fn to_kurbo_affine(transform: Affine) -> kurbo::Affine {
    kurbo::Affine::new(transform.coeffs())
}

/// Converts a molt [`Rect`] to a [`kurbo::Rect`].
pub fn to_kurbo_rect(rect: Rect) -> kurbo::Rect {
    kurbo::Rect::new(rect.left, rect.top, rect.right, rect.bottom)
}

/// Converts a molt [`Offset`](molt_core::Offset) to a [`kurbo::Point`].
pub fn to_kurbo_point(offset: molt_core::Offset) -> Point {
    Point::new(offset.dx, offset.dy)
}

/// Converts a molt [`Color`] (straight-alpha sRGB) to a [`peniko::Color`].
pub fn to_peniko_color(color: Color) -> peniko::Color {
    peniko::Color::new([color.r, color.g, color.b, color.a])
}

/// Converts a molt [`Path`] to a [`BezPath`], element by element.
pub fn to_bez_path(path: &Path) -> BezPath {
    let mut bez = BezPath::new();
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) => bez.move_to(to_kurbo_point(p)),
            PathEl::LineTo(p) => bez.line_to(to_kurbo_point(p)),
            PathEl::QuadTo(c, p) => bez.quad_to(to_kurbo_point(c), to_kurbo_point(p)),
            PathEl::CubicTo(c1, c2, p) => {
                bez.curve_to(to_kurbo_point(c1), to_kurbo_point(c2), to_kurbo_point(p));
            }
            PathEl::Close => bez.close_path(),
        }
    }
    bez
}

/// Maps a molt [`PathFillType`] to vello's fill rule.
pub fn to_peniko_fill(fill_type: PathFillType) -> Fill {
    match fill_type {
        PathFillType::NonZero => Fill::NonZero,
        PathFillType::EvenOdd => Fill::EvenOdd,
    }
}

/// A rounded rectangle as a kurbo shape, from [`to_kurbo_rrect`].
#[derive(Clone, Debug, PartialEq)]
pub enum KurboRRect {
    /// All corners are circular and fit without scaling, so kurbo's own
    /// rounded rectangle is exact.
    Rounded(RoundedRect),
    /// Some corner is elliptical or the radii had to be scaled to fit: the
    /// outline built by [`Path::add_rrect`].
    Path(BezPath),
}

/// Converts a molt [`RRect`] to a kurbo shape.
///
/// molt corners are elliptical and are scaled down together when they do
/// not fit, as in Flutter. [`kurbo::RoundedRect`] only has circular corners
/// and clamps each radius on its own, so it is used only when it gives the
/// same shape: every corner circular (or square) and no radius larger than
/// half the shorter side. Otherwise the outline is built with
/// [`Path::add_rrect`].
pub fn to_kurbo_rrect(rrect: RRect) -> KurboRRect {
    let bounds = to_kurbo_rect(rrect.rect).abs();
    let limit = bounds.width().min(bounds.height()) / 2.0;
    let corners = [
        rrect.top_left,
        rrect.top_right,
        rrect.bottom_right,
        rrect.bottom_left,
    ];
    // A corner with either radius at or below zero is square.
    let circular = corners.map(|r| {
        if r.x <= 0.0 || r.y <= 0.0 {
            Some(0.0)
        } else if r.x == r.y && r.x <= limit {
            Some(r.x)
        } else {
            None
        }
    });
    if let [Some(tl), Some(tr), Some(br), Some(bl)] = circular {
        KurboRRect::Rounded(RoundedRect::from_rect(bounds, (tl, tr, br, bl)))
    } else {
        let mut path = Path::new();
        path.add_rrect(rrect);
        KurboRRect::Path(to_bez_path(&path))
    }
}

/// The stroke width that draws one device pixel under `transform`.
fn hairline_width(transform: kurbo::Affine) -> f64 {
    let scale = transform.determinant().abs().sqrt();
    if scale > 0.0 && scale.is_finite() {
        1.0 / scale
    } else {
        1.0
    }
}

/// The kurbo stroke for `paint` under `transform`: the paint's width, cap,
/// join and miter limit.
fn stroke_style(paint: &Paint, transform: kurbo::Affine) -> Stroke {
    let width = if paint.stroke_width > 0.0 {
        paint.stroke_width
    } else {
        hairline_width(transform)
    };
    let join = match paint.stroke_join {
        StrokeJoin::Miter => Join::Miter,
        StrokeJoin::Round => Join::Round,
        StrokeJoin::Bevel => Join::Bevel,
    };
    let cap = match paint.stroke_cap {
        StrokeCap::Butt => Cap::Butt,
        StrokeCap::Round => Cap::Round,
        StrokeCap::Square => Cap::Square,
    };
    Stroke::new(width)
        .with_join(join)
        .with_miter_limit(paint.stroke_miter_limit)
        .with_caps(cap)
}

/// Maps a molt [`BlendMode`] to vello's mix and compose pair.
///
/// The Porter-Duff modes map to [`Compose`] with [`Mix::Normal`], the
/// separable and non-separable modes to [`Mix`] with [`Compose::SrcOver`].
/// vello has no counterpart of Flutter's `modulate`, which multiplies alpha
/// too: it maps to [`Mix::Multiply`], which matches it where both colors
/// are opaque. This mapping is what a `SaveLayer` uses; single draws with
/// `modulate` are drawn in two passes that are much closer (see the crate
/// docs). [`BlendMode::Plus`] is [`Compose::Plus`].
pub fn to_peniko_blend(mode: BlendMode) -> peniko::BlendMode {
    let compose = |c| peniko::BlendMode::new(Mix::Normal, c);
    let mix = |m| peniko::BlendMode::new(m, Compose::SrcOver);
    match mode {
        BlendMode::Clear => compose(Compose::Clear),
        BlendMode::Src => compose(Compose::Copy),
        BlendMode::Dst => compose(Compose::Dest),
        BlendMode::SrcOver => compose(Compose::SrcOver),
        BlendMode::DstOver => compose(Compose::DestOver),
        BlendMode::SrcIn => compose(Compose::SrcIn),
        BlendMode::DstIn => compose(Compose::DestIn),
        BlendMode::SrcOut => compose(Compose::SrcOut),
        BlendMode::DstOut => compose(Compose::DestOut),
        BlendMode::SrcATop => compose(Compose::SrcAtop),
        BlendMode::DstATop => compose(Compose::DestAtop),
        BlendMode::Xor => compose(Compose::Xor),
        BlendMode::Plus => compose(Compose::Plus),
        BlendMode::Modulate | BlendMode::Multiply => mix(Mix::Multiply),
        BlendMode::Screen => mix(Mix::Screen),
        BlendMode::Overlay => mix(Mix::Overlay),
        BlendMode::Darken => mix(Mix::Darken),
        BlendMode::Lighten => mix(Mix::Lighten),
        BlendMode::ColorDodge => mix(Mix::ColorDodge),
        BlendMode::ColorBurn => mix(Mix::ColorBurn),
        BlendMode::HardLight => mix(Mix::HardLight),
        BlendMode::SoftLight => mix(Mix::SoftLight),
        BlendMode::Difference => mix(Mix::Difference),
        BlendMode::Exclusion => mix(Mix::Exclusion),
        BlendMode::Hue => mix(Mix::Hue),
        BlendMode::Saturation => mix(Mix::Saturation),
        BlendMode::Color => mix(Mix::Color),
        BlendMode::Luminosity => mix(Mix::Luminosity),
    }
}

/// Converts a molt [`Gradient`] to a [`peniko::Gradient`], with every stop's
/// alpha scaled by `alpha`.
///
/// Returns `None` when the gradient has no stops, and nothing should be
/// drawn. Stop offsets are clamped to `0..=1` and made non-decreasing, as
/// Skia does. Colors are interpolated in sRGB with straight alpha, as in
/// Flutter. A single stop gives a gradient of one flat color.
///
/// [`TileMode::Clamp`], [`Repeated`](TileMode::Repeated) and
/// [`Mirror`](TileMode::Mirror) map to [`Extend::Pad`], [`Extend::Repeat`]
/// and [`Extend::Reflect`]. peniko has no decal mode. For
/// [`TileMode::Decal`] the gradient pads, and the draw must be clipped to
/// [`decal_clip`], the area where the gradient is inside its range. When
/// there is no such area (a two-point radial gradient whose start circle
/// pokes out of its end circle, or a zero-length linear gradient) the ramp
/// instead gets fully transparent stops at offsets `0` and `1`; vello's
/// 512-sample ramp then leaves a sliver of one sample transparent at each
/// end.
pub fn to_peniko_gradient(gradient: &Gradient, alpha: f32) -> Option<peniko::Gradient> {
    let mut stops: Vec<(f32, peniko::Color)> = Vec::with_capacity(gradient.stops().len() + 4);
    let mut last = 0.0_f32;
    for stop in gradient.stops().iter() {
        let offset = narrow(stop.offset.clamp(0.0, 1.0)).max(last);
        last = offset;
        stops.push((offset, to_peniko_color(stop.color.scale_alpha(alpha))));
    }
    let (&(first_offset, first), &(last_offset, last_color)) = (stops.first()?, stops.last()?);
    if stops.len() == 1 {
        stops.push((1.0, first));
    }
    let extend = match gradient.tile_mode() {
        TileMode::Clamp => Extend::Pad,
        TileMode::Repeated => Extend::Repeat,
        TileMode::Mirror => Extend::Reflect,
        TileMode::Decal if decal_clip(gradient).is_some() => Extend::Pad,
        TileMode::Decal => {
            // Inside 0..=1 the end colors still continue to the ends. vello
            // samples the ramp at `i / 511` and takes the first stop at an
            // offset, so a transparent stop at 0 before the first color
            // wins at 0, but at 1 the last color would win. The last color
            // therefore ends one ramp sample early.
            for stop in &mut stops {
                stop.0 = stop.0.min(DECAL_END);
            }
            if first_offset > 0.0 {
                stops.insert(0, (0.0, first));
            }
            if last_offset < DECAL_END {
                stops.push((DECAL_END, last_color));
            }
            stops.insert(0, (0.0, first.with_alpha(0.0)));
            stops.push((1.0, last_color.with_alpha(0.0)));
            Extend::Pad
        }
    };
    let base = match gradient {
        Gradient::Linear { from, to, .. } => {
            peniko::Gradient::new_linear(to_kurbo_point(*from), to_kurbo_point(*to))
        }
        Gradient::Radial {
            center,
            radius,
            focal: None,
            ..
        } => peniko::Gradient::new_radial(to_kurbo_point(*center), narrow(*radius)),
        Gradient::Radial {
            center,
            radius,
            focal: Some(focal),
            focal_radius,
            ..
        } => peniko::Gradient::new_two_point_radial(
            to_kurbo_point(*focal),
            narrow(*focal_radius),
            to_kurbo_point(*center),
            narrow(*radius),
        ),
        Gradient::Sweep {
            center,
            start_angle,
            end_angle,
            ..
        } => peniko::Gradient::new_sweep(to_kurbo_point(*center), narrow(*start_angle), narrow(*end_angle)),
    };
    Some(
        base.with_extend(extend)
            .with_interpolation_alpha_space(InterpolationAlphaSpace::Unpremultiplied)
            .with_stops(stops.as_slice()),
    )
}

/// How far the areas from [`decal_clip`] reach where they are unbounded, in
/// the gradient's coordinates.
const DECAL_EXTENT: f64 = 1.0e5;

/// The area where a [`TileMode::Decal`] gradient is inside its `0..=1`
/// range, in the gradient's own coordinates (before its transform), or
/// `None` for other tile modes and for gradients without such an area.
///
/// - linear: the band between the lines through `from` and `to` across
///   the gradient
/// - radial: the end circle, when the focal circle lies inside it
/// - sweep: the wedge from `start_angle` to `end_angle`
pub fn decal_clip(gradient: &Gradient) -> Option<BezPath> {
    if gradient.tile_mode() != TileMode::Decal {
        return None;
    }
    let e = DECAL_EXTENT;
    let mut path = BezPath::new();
    match gradient {
        Gradient::Linear { from, to, .. } => {
            let (from, to) = (to_kurbo_point(*from), to_kurbo_point(*to));
            let along = to - from;
            let length = along.hypot();
            if !(length > 0.0 && length.is_finite()) {
                return None;
            }
            let across = kurbo::Vec2::new(-along.y, along.x) * (e / length);
            path.move_to(from + across);
            path.line_to(to + across);
            path.line_to(to - across);
            path.line_to(from - across);
            path.close_path();
        }
        Gradient::Radial {
            center,
            radius,
            focal,
            focal_radius,
            ..
        } => {
            let inside = focal.is_none_or(|f| (f - *center).distance() + focal_radius.max(0.0) <= *radius);
            if !inside {
                return None;
            }
            let circle = kurbo::Circle::new(to_kurbo_point(*center), radius.max(0.0));
            path.extend(circle.path_elements(1e-3));
        }
        Gradient::Sweep {
            center,
            start_angle,
            end_angle,
            ..
        } => {
            let center = to_kurbo_point(*center);
            let sweep = (end_angle - start_angle).clamp(-TAU, TAU);
            let arc = kurbo::Arc::new(center, (e, e), *start_angle, sweep, 0.0);
            path.move_to(center);
            path.line_to(center + kurbo::Vec2::new(e * start_angle.cos(), e * start_angle.sin()));
            for el in arc.append_iter(1.0) {
                path.push(el);
            }
            path.close_path();
        }
    }
    Some(path)
}

/// Where the last color of a decal gradient ends: one sample of vello's
/// 512-sample color ramp before `1.0`.
const DECAL_END: f32 = 510.0 / 511.0;

/// Narrows to `f32` for vello, which stores gradient geometry and stops in
/// single precision.
#[allow(clippy::cast_possible_truncation)]
fn narrow(value: f64) -> f32 {
    value as f32
}

/// What a draw is painted with.
#[derive(Clone, Debug)]
struct Source {
    brush: Brush,
    /// Maps brush coordinates into the shape's coordinates.
    transform: Option<kurbo::Affine>,
    /// For decal gradients, the area to clip to, in brush coordinates.
    clip: Option<BezPath>,
}

impl Source {
    fn image(brush: Brush, transform: kurbo::Affine) -> Self {
        Self {
            brush,
            transform: Some(transform),
            clip: None,
        }
    }
}

/// The brush for `paint`, or `None` when nothing should be drawn.
///
/// `brush_base` maps the paint's local coordinates into the coordinates of
/// the shape, for draws whose shape is not in local coordinates.
fn paint_source(paint: &Paint, brush_base: Option<kurbo::Affine>) -> Option<Source> {
    match &paint.shader {
        None => Some(Source {
            brush: Brush::Solid(to_peniko_color(paint.color)),
            transform: None,
            clip: None,
        }),
        Some(Shader::Gradient(gradient)) => {
            let brush = to_peniko_gradient(gradient, paint.color.a.clamp(0.0, 1.0))?;
            let local = gradient.transform().map(to_kurbo_affine);
            let transform = match (brush_base, local) {
                (Some(base), Some(local)) => Some(base * local),
                (base, local) => base.or(local),
            };
            Some(Source {
                brush: Brush::Gradient(brush),
                transform,
                clip: decal_clip(gradient),
            })
        }
    }
}

/// The color a blurred fill is drawn with: the paint color, or the average
/// stop color of a gradient scaled by the paint color's alpha.
fn blur_color(paint: &Paint) -> peniko::Color {
    let Some(Shader::Gradient(gradient)) = &paint.shader else {
        return to_peniko_color(paint.color);
    };
    let stops = gradient.stops();
    if stops.is_empty() {
        return peniko::Color::TRANSPARENT;
    }
    let mut sum = [0.0_f32; 4];
    for stop in stops.iter() {
        let c = stop.color;
        for (acc, v) in sum.iter_mut().zip([c.r, c.g, c.b, c.a]) {
            *acc += v;
        }
    }
    let n = narrow(index_to_f64(stops.len()));
    let [r, g, b, a] = sum.map(|v| v / n);
    to_peniko_color(Color::new(r, g, b, a * paint.color.a))
}

/// Converts a count to `f64`. Counts here are tiny.
#[allow(clippy::cast_precision_loss)]
fn index_to_f64(i: usize) -> f64 {
    i as f64
}

/// Whether a shape is filled with a fill rule or stroked with the paint's
/// stroke style.
#[derive(Clone, Copy, Debug)]
enum Style {
    Fill(Fill),
    Stroke,
}

/// The rounded rectangle a blurred fill is drawn as.
#[derive(Clone, Copy, Debug)]
struct BlurShape {
    rect: kurbo::Rect,
    radius: f64,
}

impl BlurShape {
    /// A blurred rectangle with square corners.
    fn rect(rect: kurbo::Rect) -> Self {
        Self { rect, radius: 0.0 }
    }

    /// The blurred stand-in for the ellipse inscribed in `rect`: exact for
    /// circles, a stadium otherwise.
    fn oval(rect: kurbo::Rect) -> Self {
        let rect = rect.abs();
        Self {
            rect,
            radius: rect.width().min(rect.height()) / 2.0,
        }
    }

    /// The blurred stand-in for `path`: its own shape when it is a
    /// rectangle, rounded rectangle or oval (see [`Path::as_rect`]), and
    /// its bounding box `bounds` otherwise.
    fn path(path: &Path, bounds: kurbo::Rect) -> Self {
        if let Some(rect) = path.as_rect() {
            Self::rect(to_kurbo_rect(rect).abs())
        } else if let Some(rrect) = path.as_rrect() {
            Self::rrect(rrect)
        } else if let Some(oval) = path.as_oval() {
            Self::oval(to_kurbo_rect(oval))
        } else {
            Self::rect(bounds.abs())
        }
    }

    /// The same shape moved by `offset`.
    fn shift(self, offset: kurbo::Vec2) -> Self {
        Self {
            rect: self.rect + offset,
            ..self
        }
    }

    /// The blurred stand-in for `rrect`: its average corner radius.
    fn rrect(rounded: RRect) -> Self {
        let bounds = to_kurbo_rect(rounded.rect).abs();
        let corners = [
            rounded.top_left,
            rounded.top_right,
            rounded.bottom_right,
            rounded.bottom_left,
        ];
        let sum: f64 = corners.iter().map(|r| r.x.max(0.0) + r.y.max(0.0)).sum();
        let radius = (sum / 8.0).min(bounds.width().min(bounds.height()) / 2.0);
        Self { rect: bounds, radius }
    }
}

/// Draws `shape` with `paint`: filled or stroked as `style` says, with the
/// paint's brush, blend mode and, for fills with a `blur` stand-in, mask
/// blur.
fn draw_shape(
    scene: &mut Scene,
    transform: kurbo::Affine,
    paint: &Paint,
    shape: &impl Shape,
    style: Style,
    blur: Option<BlurShape>,
) {
    let Some(source) = paint_source(paint, None) else {
        return;
    };
    draw_with_source(scene, transform, paint, &source, shape, style, blur);
}

/// One blended pass of a draw: the vello blend (`None` for plain
/// source-over, which needs no layer), the brush, and the color a blurred
/// fill uses in place of the brush.
struct Pass {
    blend: Option<peniko::BlendMode>,
    brush: Brush,
    blur_color: peniko::Color,
}

/// The passes that draw `source` with `paint`'s blend mode.
///
/// vello applies a layer's clip to the layer content only, then blends the
/// result over the whole tile, so a mode that changes the destination
/// where the source is transparent would also wipe out the backdrop next
/// to the shape. Those modes are rewritten as passes that each leave such
/// pixels alone. Below `c` is the shape's coverage, `s` the source with
/// alpha `sa`, `d` the destination with alpha `da` (colors premultiplied),
/// and `o` the source made opaque (its color with alpha one):
///
/// - clear: dst-out with an opaque source, `d * (1 - c)`. Exact.
/// - src: that, then plus with the source. Exact.
/// - dst-in: dst-out with the source alpha inverted,
///   `d * (1 - c * (1 - sa))`. Exact for colors and gradients; images
///   count as opaque.
/// - src-in, src-out, dst-atop and modulate: each of these is `sa` times
///   the same mode applied to `o` (for example src-in is `s * da = sa *
///   (o * da)`). So the draw is the mode's stand-in with `o` (src-atop,
///   xor, dst-over and multiply composited src-atop, which agree with the
///   modes for an opaque source and leave `d` alone where `c` is zero),
///   followed by the dst-in pass above, which scales the result by `sa`
///   inside the shape. The second pass is skipped for an opaque color.
///   Exact for opaque sources, and inside the shape (`c` of 0 or 1) for
///   translucent colors and gradients. On anti-aliased edges under a
///   translucent source the result is off by `c * (1 - c) * (1 - sa) *
///   (d - m)`, where `m` is the mode applied to `o`: at most a quarter of
///   `1 - sa`. Images count as opaque: the image's own alpha is not
///   separated from its color. Mask-blurred fills are all edge, so the
///   edge error applies across the blur.
/// - modulate's stand-in, multiply composited src-atop, gives
///   `c * o * d + (1 - c) * d` over an opaque destination, the true
///   modulate. Over a translucent destination (`0 < da < 1`) vello's
///   multiply also mixes in the plain source color where the destination
///   is see-through (the W3C `(1 - da) * o` term), which leaves the color
///   too light, inside the shape, by `sa * da * (1 - da) * o * (1 - d /
///   da)` per channel. The alpha is exact, and so is everything over a
///   transparent destination.
fn passes(paint: &Paint, source: &Source) -> Vec<Pass> {
    let normal = |blend: Option<peniko::BlendMode>| Pass {
        blend,
        brush: source.brush.clone(),
        blur_color: blur_color(paint),
    };
    let dst_out = |brush: Brush, blur_color: peniko::Color| Pass {
        blend: Some(Compose::DestOut.into()),
        brush,
        blur_color,
    };
    let opaque = peniko::Color::BLACK;
    // `d * (1 - c * (1 - sa))`: dst-out with the source alpha inverted.
    let scale_by_alpha = || {
        let inverted = |c: peniko::Color| opaque.with_alpha(1.0 - c.components[3]);
        let brush = match &source.brush {
            Brush::Solid(c) => Brush::Solid(inverted(*c)),
            Brush::Gradient(g) => {
                let mut g = g.clone();
                for stop in g.stops.iter_mut() {
                    let alpha = stop.color.components[3];
                    *stop = stop.with_alpha(1.0 - alpha);
                }
                Brush::Gradient(g)
            }
            Brush::Image(_) => Brush::Solid(inverted(peniko::Color::BLACK.with_alpha(paint.color.a))),
        };
        dst_out(brush, inverted(blur_color(paint)))
    };
    // The mode's stand-in with the source made opaque, then the scale by
    // the source alpha unless that is one everywhere.
    let opaque_then_alpha = |blend: peniko::BlendMode| {
        let brush = match &source.brush {
            Brush::Solid(c) => Brush::Solid(c.with_alpha(1.0)),
            Brush::Gradient(g) => {
                let mut g = g.clone();
                for stop in g.stops.iter_mut() {
                    *stop = stop.with_alpha(1.0);
                }
                Brush::Gradient(g)
            }
            Brush::Image(image) => {
                let mut image = image.clone();
                image.sampler.alpha = 1.0;
                Brush::Image(image)
            }
        };
        let mut passes = vec![Pass {
            blend: Some(blend),
            brush,
            blur_color: blur_color(paint).with_alpha(1.0),
        }];
        if !is_opaque_color(&source.brush, paint) {
            passes.push(scale_by_alpha());
        }
        passes
    };
    match paint.blend_mode {
        BlendMode::SrcOver => vec![normal(None)],
        BlendMode::Clear => vec![dst_out(Brush::Solid(opaque), opaque)],
        BlendMode::Src => vec![
            dst_out(Brush::Solid(opaque), opaque),
            normal(Some(Compose::Plus.into())),
        ],
        BlendMode::DstIn => vec![scale_by_alpha()],
        BlendMode::SrcIn => opaque_then_alpha(Compose::SrcAtop.into()),
        BlendMode::SrcOut => opaque_then_alpha(Compose::Xor.into()),
        BlendMode::DstATop => opaque_then_alpha(Compose::DestOver.into()),
        BlendMode::Modulate => opaque_then_alpha(peniko::BlendMode::new(Mix::Multiply, Compose::SrcAtop)),
        mode => vec![normal(Some(to_peniko_blend(mode)))],
    }
}

/// Whether `brush` is a solid color with alpha one, for which the alpha
/// pass of [`passes`] changes nothing. A blurred fill uses the paint's
/// color, so the paint color must be opaque too.
fn is_opaque_color(brush: &Brush, paint: &Paint) -> bool {
    matches!(brush, Brush::Solid(c) if c.components[3] >= 1.0)
        && paint.shader.is_none()
        && paint.color.a >= 1.0
}

/// [`draw_shape`] with an explicit source.
fn draw_with_source(
    scene: &mut Scene,
    transform: kurbo::Affine,
    paint: &Paint,
    source: &Source,
    shape: &impl Shape,
    style: Style,
    blur: Option<BlurShape>,
) {
    let sigma = match (style, blur) {
        (Style::Fill(_), Some(blur)) => paint.effective_blur_sigma().map(|sigma| (sigma, blur)),
        _ => None,
    };
    let stroke = matches!(style, Style::Stroke).then(|| stroke_style(paint, transform));
    // The area a blend layer is clipped to. Every pass leaves the
    // destination alone where the source is transparent, so the bounding
    // box is enough.
    let bounds = match (sigma, &stroke) {
        (Some((sigma, blur)), _) => blur_extent(transform, blur.rect, sigma),
        (None, Some(stroke)) => {
            // Miters reach at most `miter_limit` half widths out and square
            // caps `sqrt(2)` half widths.
            let reach = stroke.width / 2.0 * stroke.miter_limit.max(2.0) + 1.0;
            shape.bounding_box().inflate(reach, reach)
        }
        (None, None) => shape.bounding_box(),
    };
    // A blur ignores the shader, so it ignores a decal clip too.
    let decal = source.clip.as_ref().filter(|_| sigma.is_none());
    for pass in passes(paint, source) {
        if let Some(blend) = pass.blend {
            scene.push_layer(Fill::NonZero, blend, 1.0, transform, &bounds);
        }
        // Inside the blend layer, so the blend still sees the backdrop.
        if let Some(clip) = decal {
            scene.push_clip_layer(
                Fill::NonZero,
                transform * source.transform.unwrap_or_default(),
                clip,
            );
        }
        match (sigma, &stroke, style) {
            (Some((sigma, blur)), ..) => draw_blurred(scene, transform, blur, pass.blur_color, sigma),
            (None, Some(stroke), _) => scene.stroke(stroke, transform, &pass.brush, source.transform, shape),
            (None, None, Style::Fill(rule)) => {
                scene.fill(rule, transform, &pass.brush, source.transform, shape);
            }
            (None, None, Style::Stroke) => {}
        }
        if decal.is_some() {
            scene.pop_layer();
        }
        if pass.blend.is_some() {
            scene.pop_layer();
        }
    }
}

/// The area a blurred rectangle visibly covers: `rect` grown by three
/// sigmas and one more device pixel for the half-pixel correction in
/// [`draw_blurred`].
fn blur_extent(transform: kurbo::Affine, rect: kurbo::Rect, sigma: f64) -> kurbo::Rect {
    let reach = 3.0 * sigma + hairline_width(transform);
    rect.inflate(reach, reach)
}

/// Draws `blur` blurred with standard deviation `sigma` in `color`.
///
/// vello's blur shader evaluates the blur at the top-left corner of each
/// pixel rather than at its center (vello 0.12 `fine.wgsl`, `CMD_BLUR_RECT`,
/// unlike its image sampling), which shifts the result half a pixel down
/// and right. Drawing under a device-space shift of half a pixel up and
/// left puts it back, so a blurred rectangle is centered where a sharp one
/// is.
fn draw_blurred(
    scene: &mut Scene,
    transform: kurbo::Affine,
    blur: BlurShape,
    color: peniko::Color,
    sigma: f64,
) {
    let corrected = kurbo::Affine::translate((-0.5, -0.5)) * transform;
    scene.draw_blurred_rounded_rect_in(
        &blur_extent(transform, blur.rect, sigma),
        corrected,
        blur.rect,
        color,
        blur.radius,
        sigma,
        false,
    );
}

/// The style a paint asks for: fill with the nonzero rule, or stroke.
fn style_of(paint: &Paint) -> Style {
    if paint.is_stroke() {
        Style::Stroke
    } else {
        Style::Fill(Fill::NonZero)
    }
}

/// The outline of an arc of the ellipse inscribed in `rect`, as Flutter's
/// `drawArc` draws it. See [`DrawOp::DrawArc`].
pub fn arc_path(rect: Rect, start_angle: f64, sweep_angle: f64, use_center: bool) -> BezPath {
    let bounds = to_kurbo_rect(rect).abs();
    let center = bounds.center();
    let radii = kurbo::Vec2::new(bounds.width() / 2.0, bounds.height() / 2.0);
    if sweep_angle.abs() >= TAU && !use_center {
        // kurbo's ellipse outline is not closed, which would leave a seam
        // in a stroke.
        let mut path = Ellipse::from_rect(bounds).to_path(1e-3);
        if path.elements().last() != Some(&kurbo::PathEl::ClosePath) {
            path.close_path();
        }
        return path;
    }
    let sweep = sweep_angle.clamp(-TAU, TAU);
    let arc = kurbo::Arc::new(center, radii, start_angle, sweep, 0.0);
    let start = center + kurbo::Vec2::new(radii.x * start_angle.cos(), radii.y * start_angle.sin());
    let mut path = BezPath::new();
    if use_center {
        path.move_to(center);
        path.line_to(start);
    } else {
        path.move_to(start);
    }
    for el in arc.append_iter(1e-3) {
        path.push(el);
    }
    if use_center {
        path.close_path();
    }
    path
}

/// The blurred stand-in for an arc of the ellipse inscribed in `rect`
/// with outline `path`: the ellipse for a full turn (with or without the
/// line to the center), the bounding box otherwise.
fn arc_blur_shape(rect: Rect, sweep_angle: f64, path: &BezPath) -> BlurShape {
    if sweep_angle.abs() >= TAU {
        BlurShape::oval(to_kurbo_rect(rect))
    } else {
        BlurShape::rect(path.bounding_box())
    }
}

/// The area between `outer` and `inner`, filled with the even-odd rule.
fn drrect_path(outer: RRect, inner: RRect) -> BezPath {
    let mut path = Path::new();
    path.add_rrect(outer);
    path.add_rrect(inner);
    to_bez_path(&path)
}

/// Whether `inner` lies inside `outer`, the condition for `drawDRRect` to
/// draw anything. Compares the bounding rectangles, as Skia does first.
fn rect_contains(outer: Rect, inner: Rect) -> bool {
    inner.left >= outer.left
        && inner.top >= outer.top
        && inner.right <= outer.right
        && inner.bottom <= outer.bottom
}

/// Maps a [`FilterQuality`] to vello's image quality.
pub fn to_image_quality(quality: FilterQuality) -> ImageQuality {
    match quality {
        FilterQuality::None => ImageQuality::Low,
        FilterQuality::Low | FilterQuality::Medium => ImageQuality::Medium,
        FilterQuality::High => ImageQuality::High,
    }
}

/// One entry of the encoder's save stack.
#[derive(Clone, Copy, Debug)]
struct Frame {
    /// Current transform from local coordinates to scene coordinates.
    transform: kurbo::Affine,
    /// Number of vello layers this frame pushed and must pop.
    layers: usize,
}

/// Plays display lists into vello scenes, caching fonts and images across
/// calls.
///
/// Each [`FontBlob`] is turned into a [`FontData`] once and kept, keyed by
/// [`FontBlob::id`]. Each [`Image`] is turned into an [`ImageData`] once,
/// keyed by [`Image::id`]. The cached [`Blob`]s keep stable ids across
/// frames, which vello's glyph cache and image atlas rely on. Keep one
/// encoder for the life of a window and call
/// [`clear_font_cache`](Self::clear_font_cache) or
/// [`clear_image_cache`](Self::clear_image_cache) if fonts or images are
/// dropped for good.
#[derive(Clone, Debug, Default)]
pub struct SceneEncoder {
    fonts: HashMap<u64, FontData>,
    images: HashMap<u64, ImageData>,
}

impl SceneEncoder {
    /// An encoder with an empty font cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends the drawing in `list` to `scene`, with `transform` mapping
    /// the list's coordinates to scene coordinates.
    ///
    /// Every vello layer the list opens is closed before this returns, and
    /// layers already open in `scene` are left alone.
    pub fn encode(&mut self, list: &DisplayList, scene: &mut Scene, transform: Affine) {
        self.play(list, scene, to_kurbo_affine(transform));
    }

    /// Drops every cached font.
    pub fn clear_font_cache(&mut self) {
        self.fonts.clear();
    }

    /// Number of fonts in the cache.
    pub fn cached_font_count(&self) -> usize {
        self.fonts.len()
    }

    /// Drops every cached image.
    pub fn clear_image_cache(&mut self) {
        self.images.clear();
    }

    /// Number of images in the cache.
    pub fn cached_image_count(&self) -> usize {
        self.images.len()
    }

    /// Plays `list` with its own frame stack starting at `base`, then pops
    /// every layer it left open.
    fn play(&mut self, list: &DisplayList, scene: &mut Scene, base: kurbo::Affine) {
        let mut stack = vec![Frame {
            transform: base,
            layers: 0,
        }];
        for op in list.ops() {
            self.op(op, scene, &mut stack);
        }
        for frame in stack.into_iter().rev() {
            pop_layers(scene, frame.layers);
        }
    }

    /// Encodes one op.
    fn op(&mut self, op: &DrawOp, scene: &mut Scene, stack: &mut Vec<Frame>) {
        // The stack always holds the base frame: only `Restore` pops, and it
        // never pops the last frame.
        let Some(top) = stack.last_mut() else {
            return;
        };
        let transform = top.transform;
        match op {
            DrawOp::Save => stack.push(Frame { transform, layers: 0 }),
            DrawOp::SaveLayer {
                bounds,
                opacity,
                blend_mode,
            } => {
                push_alpha_layer(scene, transform, *bounds, *opacity, *blend_mode);
                stack.push(Frame { transform, layers: 1 });
            }
            DrawOp::Restore => {
                if stack.len() > 1
                    && let Some(frame) = stack.pop()
                {
                    pop_layers(scene, frame.layers);
                }
            }
            DrawOp::Transform(t) => top.transform = transform * to_kurbo_affine(*t),
            DrawOp::ClipRect(rect) => {
                scene.push_clip_layer(Fill::NonZero, transform, &to_kurbo_rect(*rect));
                top.layers += 1;
            }
            DrawOp::ClipRRect(rrect) => {
                match to_kurbo_rrect(*rrect) {
                    KurboRRect::Rounded(shape) => scene.push_clip_layer(Fill::NonZero, transform, &shape),
                    KurboRRect::Path(shape) => scene.push_clip_layer(Fill::NonZero, transform, &shape),
                }
                top.layers += 1;
            }
            DrawOp::ClipPath(path) => {
                scene.push_clip_layer(to_peniko_fill(path.fill_type()), transform, &to_bez_path(path));
                top.layers += 1;
            }
            DrawOp::DrawDisplayList(nested) => self.play(nested, scene, transform),
            draw => self.draw(draw, scene, transform),
        }
    }

    /// Encodes one op that draws, under `transform`. State ops and nested
    /// lists are handled by [`op`](Self::op).
    fn draw(&mut self, op: &DrawOp, scene: &mut Scene, transform: kurbo::Affine) {
        match op {
            DrawOp::DrawRect { rect, paint } => {
                let rect = to_kurbo_rect(*rect);
                let blur = Some(BlurShape::rect(rect.abs()));
                draw_shape(scene, transform, paint, &rect, style_of(paint), blur);
            }
            DrawOp::DrawRRect { rrect, paint } => {
                let blur = Some(BlurShape::rrect(*rrect));
                match to_kurbo_rrect(*rrect) {
                    KurboRRect::Rounded(shape) => {
                        draw_shape(scene, transform, paint, &shape, style_of(paint), blur);
                    }
                    KurboRRect::Path(shape) => {
                        draw_shape(scene, transform, paint, &shape, style_of(paint), blur);
                    }
                }
            }
            DrawOp::DrawOval { rect, paint } => {
                let rect = to_kurbo_rect(*rect);
                let blur = Some(BlurShape::oval(rect));
                draw_shape(
                    scene,
                    transform,
                    paint,
                    &Ellipse::from_rect(rect),
                    style_of(paint),
                    blur,
                );
            }
            DrawOp::DrawLine { p1, p2, paint } => {
                let line = Line::new(to_kurbo_point(*p1), to_kurbo_point(*p2));
                draw_shape(scene, transform, paint, &line, Style::Stroke, None);
            }
            DrawOp::DrawPath { path, paint } => {
                let bez = to_bez_path(path);
                let blur = Some(BlurShape::path(path, bez.bounding_box()));
                let style = if paint.is_stroke() {
                    Style::Stroke
                } else {
                    Style::Fill(to_peniko_fill(path.fill_type()))
                };
                draw_shape(scene, transform, paint, &bez, style, blur);
            }
            DrawOp::DrawPaint { paint } => draw_paint(scene, transform, paint),
            DrawOp::DrawDRRect { outer, inner, paint } => {
                if rect_contains(outer.rect, inner.rect) {
                    let path = drrect_path(*outer, *inner);
                    let blur = Some(BlurShape::rect(path.bounding_box()));
                    let style = if paint.is_stroke() {
                        Style::Stroke
                    } else {
                        Style::Fill(Fill::EvenOdd)
                    };
                    draw_shape(scene, transform, paint, &path, style, blur);
                }
            }
            DrawOp::DrawArc {
                rect,
                start_angle,
                sweep_angle,
                use_center,
                paint,
            } => {
                let path = arc_path(*rect, *start_angle, *sweep_angle, *use_center);
                let blur = Some(arc_blur_shape(*rect, *sweep_angle, &path));
                draw_shape(scene, transform, paint, &path, style_of(paint), blur);
            }
            DrawOp::DrawShadow {
                path,
                color,
                elevation,
                ..
            } => draw_shadow(scene, transform, path, *color, *elevation),
            DrawOp::DrawImage { image, offset, paint } => {
                let dst = image.bounds().shift(*offset);
                self.draw_image(scene, transform, image, image.bounds(), dst, paint);
            }
            DrawOp::DrawImageRect {
                image,
                src,
                dst,
                paint,
            } => {
                self.draw_image(scene, transform, image, *src, *dst, paint);
            }
            DrawOp::DrawGlyphRun { run, origin, paint } => {
                self.draw_glyph_run(scene, run, transform, *origin, paint);
            }
            DrawOp::Save
            | DrawOp::SaveLayer { .. }
            | DrawOp::Restore
            | DrawOp::Transform(_)
            | DrawOp::ClipRect(_)
            | DrawOp::ClipRRect(_)
            | DrawOp::ClipPath(_)
            | DrawOp::DrawDisplayList(_) => {}
        }
    }

    /// Draws the `src` part of `image` scaled into `dst`.
    fn draw_image(
        &mut self,
        scene: &mut Scene,
        transform: kurbo::Affine,
        image: &Image,
        src: Rect,
        dst: Rect,
        paint: &Paint,
    ) {
        if image.width() == 0 || image.height() == 0 || src.width() == 0.0 || src.height() == 0.0 {
            return;
        }
        let sampler = ImageSampler::new()
            .with_extend(Extend::Pad)
            .with_quality(to_image_quality(paint.filter_quality))
            .with_alpha(if paint.color.a.is_nan() {
                1.0
            } else {
                paint.color.a.clamp(0.0, 1.0)
            });
        let brush = Brush::Image(ImageBrush {
            image: self.image(image).clone(),
            sampler,
        });
        // Image pixels to local coordinates: `src` lands on `dst`.
        let brush_transform = kurbo::Affine::translate((dst.left, dst.top))
            * kurbo::Affine::scale_non_uniform(dst.width() / src.width(), dst.height() / src.height())
            * kurbo::Affine::translate((-src.left, -src.top));
        draw_with_source(
            scene,
            transform,
            paint,
            &Source::image(brush, brush_transform),
            &to_kurbo_rect(dst),
            Style::Fill(Fill::NonZero),
            None,
        );
    }

    /// The cached vello image for `image`, created on first use.
    fn image(&mut self, image: &Image) -> &ImageData {
        self.images.entry(image.id()).or_insert_with(|| {
            let bytes: Arc<[u8]> = Arc::clone(image.data());
            ImageData {
                data: Blob::new(Arc::new(bytes)),
                format: ImageFormat::Rgba8,
                alpha_type: ImageAlphaType::Alpha,
                width: image.width(),
                height: image.height(),
            }
        })
    }

    /// Draws `run` at `origin` in the coordinates `transform` maps to the
    /// scene, with `paint`'s brush, blend mode and stroke style.
    ///
    /// The paint's shader stays in the canvas coordinates, so a gradient
    /// spans the text as it would span a rectangle drawn in the same place.
    /// A blend mode wraps each pass in a layer clipped to the run's ink
    /// bounds, grown by the stroke's reach and a pixel for anti-aliasing,
    /// or to the whole surface when the run reports empty bounds. Strokes
    /// are drawn unhinted: vello builds hinted outlines at the device size
    /// but applies the stroke width as given, which would thin the stroke
    /// under a scale. Mask blur is ignored and the glyphs are drawn sharp:
    /// vello's only blur is for rounded rectangles.
    fn draw_glyph_run(
        &mut self,
        scene: &mut Scene,
        run: &GlyphRun,
        transform: kurbo::Affine,
        origin: molt_core::Offset,
        paint: &Paint,
    ) {
        // Nothing to draw, and vello would still parse the font. vello also
        // panics on font data it cannot parse, so obviously broken data is
        // skipped here.
        if run.glyphs.is_empty() || !looks_like_font(run.font.data(), run.font.index()) {
            return;
        }
        let Some(source) = paint_source(paint, None) else {
            return;
        };
        let at = transform * kurbo::Affine::translate((origin.dx, origin.dy));
        // The brush is in canvas coordinates. vello maps it with the run
        // transform, which includes the origin, so the origin is undone.
        // Solid colors ignore it.
        let brush_transform =
            Some(kurbo::Affine::translate((-origin.dx, -origin.dy)) * source.transform.unwrap_or_default());
        let stroke = paint.is_stroke().then(|| stroke_style(paint, at));
        let bounds = to_kurbo_rect(run.bounds);
        let bounds = if bounds.is_finite() && bounds.area() > 0.0 {
            let reach = stroke
                .as_ref()
                .map_or(0.0, |s| s.width / 2.0 * s.miter_limit.max(2.0))
                + hairline_width(at);
            Some(bounds.inflate(reach, reach))
        } else {
            None
        };
        let skew = run
            .synthetic_skew
            .map(|angle| kurbo::Affine::skew(f64::from(angle).tan(), 0.0));
        let font = self.font(&run.font).clone();
        let glyphs = || {
            run.glyphs.iter().map(|g| vello::Glyph {
                id: g.id,
                x: g.x,
                y: g.y,
            })
        };
        // Without bounds, a device-space rectangle far larger than any
        // surface.
        let e = UNBOUNDED_LAYER_EXTENT;
        let (layer_transform, layer_clip) = bounds
            .map_or((kurbo::Affine::IDENTITY, kurbo::Rect::new(-e, -e, e, e)), |b| {
                (at, b)
            });
        for pass in passes(paint, &source) {
            if let Some(blend) = pass.blend {
                scene.push_layer(Fill::NonZero, blend, 1.0, layer_transform, &layer_clip);
            }
            if let Some(clip) = &source.clip {
                scene.push_clip_layer(
                    Fill::NonZero,
                    transform * source.transform.unwrap_or_default(),
                    clip,
                );
            }
            let draw = scene
                .draw_glyphs(&font)
                .font_size(run.font_size)
                .transform(at)
                .glyph_transform(skew)
                .brush_transform(brush_transform)
                .normalized_coords(&run.normalized_coords)
                .hint(run.hint && stroke.is_none())
                .brush(&pass.brush);
            match &stroke {
                Some(stroke) => draw.draw(stroke, glyphs()),
                None => draw.draw(Fill::NonZero, glyphs()),
            }
            if source.clip.is_some() {
                scene.pop_layer();
            }
            if pass.blend.is_some() {
                scene.pop_layer();
            }
        }
    }

    /// The cached vello font for `blob`, created on first use.
    fn font(&mut self, blob: &FontBlob) -> &FontData {
        self.fonts.entry(blob.id()).or_insert_with(|| {
            let bytes: Arc<[u8]> = Arc::clone(blob.data());
            FontData::new(Blob::new(Arc::new(bytes)), blob.index())
        })
    }
}

/// Reads a big-endian `u16` at `at`.
fn read_u16(data: &[u8], at: usize) -> Option<u16> {
    let bytes = data.get(at..at.checked_add(2)?)?;
    Some(u16::from_be_bytes([bytes[0], bytes[1]]))
}

/// Reads a big-endian `u32` at `at`.
fn read_u32(data: &[u8], at: usize) -> Option<u32> {
    let bytes = data.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

/// Whether `data` has a well-formed OpenType header and table directory for
/// face `index`.
///
/// vello unwraps the result of parsing the font when it draws glyphs, so a
/// blob that is not a font would panic there. This catches empty and
/// truncated data and files that are not fonts at all. It does not check
/// the tables themselves.
fn looks_like_font(data: &[u8], index: u32) -> bool {
    const TRUETYPE: u32 = 0x0001_0000;
    const OPENTYPE: u32 = u32::from_be_bytes(*b"OTTO");
    const APPLE: u32 = u32::from_be_bytes(*b"true");
    const COLLECTION: u32 = u32::from_be_bytes(*b"ttcf");

    let face_offset = match read_u32(data, 0) {
        Some(COLLECTION) => {
            let Some(count) = read_u32(data, 8) else {
                return false;
            };
            if index >= count {
                return false;
            }
            let Some(entry) = usize::try_from(index)
                .ok()
                .and_then(|i| i.checked_mul(4)?.checked_add(12))
            else {
                return false;
            };
            match read_u32(data, entry).and_then(|o| usize::try_from(o).ok()) {
                Some(offset) => offset,
                None => return false,
            }
        }
        Some(TRUETYPE | OPENTYPE | APPLE) if index == 0 => 0,
        _ => return false,
    };
    if !matches!(read_u32(data, face_offset), Some(TRUETYPE | OPENTYPE | APPLE)) {
        return false;
    }
    let Some(num_tables) = face_offset.checked_add(4).and_then(|at| read_u16(data, at)) else {
        return false;
    };
    let directory_end = usize::from(num_tables)
        .checked_mul(16)
        .and_then(|len| len.checked_add(12))
        .and_then(|len| len.checked_add(face_offset));
    directory_end.is_some_and(|end| end <= data.len())
}

/// Pushes the layer for a `SaveLayer`, composited with `opacity` and
/// `blend_mode`.
///
/// The layer is clipped to `bounds` (in local coordinates) when given, and
/// otherwise to a device-space rectangle far larger than any surface. A NaN
/// opacity counts as fully opaque. Other values are clamped to `0..=1`.
fn push_alpha_layer(
    scene: &mut Scene,
    transform: kurbo::Affine,
    bounds: Option<Rect>,
    opacity: f32,
    blend_mode: BlendMode,
) {
    let alpha = if opacity.is_nan() {
        1.0
    } else {
        opacity.clamp(0.0, 1.0)
    };
    // Without bounds, clip to a huge device-space rectangle. Using the
    // identity rather than `transform` keeps a degenerate transform from
    // collapsing the layer to nothing.
    let e = UNBOUNDED_LAYER_EXTENT;
    let (clip, clip_transform) = bounds
        .map_or((kurbo::Rect::new(-e, -e, e, e), kurbo::Affine::IDENTITY), |b| {
            (to_kurbo_rect(b), transform)
        });
    scene.push_layer(
        Fill::NonZero,
        to_peniko_blend(blend_mode),
        alpha,
        clip_transform,
        &clip,
    );
}

/// Fills everything inside the clips with `paint`, for `DrawPaint`.
///
/// The fill is a rectangle far larger than any surface in device space, so
/// only the clips limit it. The brush keeps the local coordinates.
fn draw_paint(scene: &mut Scene, transform: kurbo::Affine, paint: &Paint) {
    let e = UNBOUNDED_LAYER_EXTENT;
    let everything = kurbo::Rect::new(-e, -e, e, e);
    if let Some(source) = paint_source(paint, Some(transform)) {
        draw_with_source(
            scene,
            kurbo::Affine::IDENTITY,
            paint,
            &source,
            &everything,
            Style::Fill(Fill::NonZero),
            None,
        );
    }
}

/// Draws the blurred layers of the shadow of `path`, for `DrawShadow`.
///
/// Each layer is the path's shape (see [`BlurShape::path`]) moved to where
/// [`shadow_layers`] puts the path's bounds.
fn draw_shadow(scene: &mut Scene, transform: kurbo::Affine, path: &Path, color: Color, elevation: f64) {
    if path.is_empty() {
        return;
    }
    let bounds = path.bounds();
    let shape = BlurShape::path(path, to_kurbo_rect(bounds));
    for layer in shadow_layers(bounds, color, elevation) {
        let offset = kurbo::Vec2::new(layer.rect.left - bounds.left, layer.rect.top - bounds.top);
        draw_blurred(
            scene,
            transform,
            shape.shift(offset),
            to_peniko_color(layer.color),
            layer.sigma,
        );
    }
}

/// Pops `count` vello layers.
fn pop_layers(scene: &mut Scene, count: usize) {
    for _ in 0..count {
        scene.pop_layer();
    }
}

/// Appends the drawing in `list` to `scene` with a temporary
/// [`SceneEncoder`].
///
/// Fonts are not cached across calls. Prefer a long-lived [`SceneEncoder`]
/// when drawing text every frame.
pub fn encode(list: &DisplayList, scene: &mut Scene, transform: Affine) {
    SceneEncoder::new().encode(list, scene, transform);
}

#[cfg(test)]
mod tests;
