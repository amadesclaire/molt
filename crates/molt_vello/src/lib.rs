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
//! - Fills use the nonzero fill rule.
//! - Strokes use the paint's width with Flutter's default style: miter
//!   joins with a miter limit of 4 and butt caps. ([`kurbo::Stroke::new`]
//!   alone would give round joins and caps.) A stroke width of zero or less is a hairline, drawn one
//!   device pixel wide: the width is divided by the current transform's
//!   scale, estimated as `sqrt(|determinant|)`.
//! - Lines are always stroked, whatever the paint style.
//! - [`Paint::anti_alias`] is ignored. vello always anti-aliases and cannot
//!   turn it off per shape.

use std::collections::HashMap;
use std::sync::Arc;

use molt_core::{Affine, Color, RRect, Rect};
use molt_paint::{DisplayList, DrawOp, FontBlob, GlyphRun, Paint, Path, PathEl};
use vello::Scene;
use vello::kurbo::{self, BezPath, Cap, Ellipse, Join, Line, Point, RoundedRect, Shape, Stroke};
use vello::peniko::{self, BlendMode, Blob, Fill, FontData};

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
    let rect = to_kurbo_rect(rrect.rect).abs();
    let limit = rect.width().min(rect.height()) / 2.0;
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
        KurboRRect::Rounded(RoundedRect::from_rect(rect, (tl, tr, br, bl)))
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

/// The kurbo stroke for `paint` under `transform`: Flutter's defaults of
/// miter joins (limit 4) and butt caps.
fn stroke_style(paint: &Paint, transform: kurbo::Affine) -> Stroke {
    let width = if paint.stroke_width > 0.0 {
        paint.stroke_width
    } else {
        hairline_width(transform)
    };
    Stroke::new(width)
        .with_join(Join::Miter)
        .with_miter_limit(4.0)
        .with_caps(Cap::Butt)
}

/// Fills or strokes `shape` according to `paint`.
fn draw_shape(scene: &mut Scene, transform: kurbo::Affine, paint: &Paint, shape: &impl Shape) {
    let color = to_peniko_color(paint.color);
    if paint.is_stroke() {
        scene.stroke(&stroke_style(paint, transform), transform, color, None, shape);
    } else {
        scene.fill(Fill::NonZero, transform, color, None, shape);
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

/// Plays display lists into vello scenes, caching fonts across calls.
///
/// Each [`FontBlob`] is turned into a [`FontData`] once and kept, keyed by
/// [`FontBlob::id`]. The cached [`Blob`] keeps a stable id across frames,
/// which vello's glyph cache relies on. Keep one encoder for the life of a
/// window and call [`clear_font_cache`](Self::clear_font_cache) if fonts are
/// dropped for good.
#[derive(Clone, Debug, Default)]
pub struct SceneEncoder {
    fonts: HashMap<u64, FontData>,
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
            DrawOp::SaveLayer { bounds, opacity } => {
                push_alpha_layer(scene, transform, *bounds, *opacity);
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
                scene.push_clip_layer(Fill::NonZero, transform, &to_bez_path(path));
                top.layers += 1;
            }
            DrawOp::DrawRect { rect, paint } => draw_shape(scene, transform, paint, &to_kurbo_rect(*rect)),
            DrawOp::DrawRRect { rrect, paint } => match to_kurbo_rrect(*rrect) {
                KurboRRect::Rounded(shape) => draw_shape(scene, transform, paint, &shape),
                KurboRRect::Path(shape) => draw_shape(scene, transform, paint, &shape),
            },
            DrawOp::DrawOval { rect, paint } => {
                let ellipse = Ellipse::from_rect(to_kurbo_rect(*rect));
                draw_shape(scene, transform, paint, &ellipse);
            }
            DrawOp::DrawLine { p1, p2, paint } => {
                let line = Line::new(to_kurbo_point(*p1), to_kurbo_point(*p2));
                let color = to_peniko_color(paint.color);
                scene.stroke(&stroke_style(paint, transform), transform, color, None, &line);
            }
            DrawOp::DrawPath { path, paint } => draw_shape(scene, transform, paint, &to_bez_path(path)),
            DrawOp::DrawGlyphRun { run, origin, paint } => {
                let at = transform * kurbo::Affine::translate((origin.dx, origin.dy));
                self.draw_glyph_run(scene, run, at, paint);
            }
            DrawOp::DrawDisplayList(nested) => self.play(nested, scene, transform),
        }
    }

    /// Draws `run` with its origin mapped by `transform`.
    fn draw_glyph_run(&mut self, scene: &mut Scene, run: &GlyphRun, transform: kurbo::Affine, paint: &Paint) {
        // Nothing to draw, and vello would still parse the font. vello also
        // panics on font data it cannot parse, so obviously broken data is
        // skipped here.
        if run.glyphs.is_empty() || !looks_like_font(run.font.data(), run.font.index()) {
            return;
        }
        let font = self.font(&run.font);
        let skew = run
            .synthetic_skew
            .map(|angle| kurbo::Affine::skew(f64::from(angle).tan(), 0.0));
        scene
            .draw_glyphs(font)
            .font_size(run.font_size)
            .transform(transform)
            .glyph_transform(skew)
            .normalized_coords(&run.normalized_coords)
            .hint(run.hint)
            .brush(to_peniko_color(paint.color))
            .draw(
                Fill::NonZero,
                run.glyphs.iter().map(|g| vello::Glyph {
                    id: g.id,
                    x: g.x,
                    y: g.y,
                }),
            );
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

/// Pushes the alpha layer for a `SaveLayer`.
///
/// The layer is clipped to `bounds` (in local coordinates) when given, and
/// otherwise to a device-space rectangle far larger than any surface. A NaN
/// opacity counts as fully opaque. Other values are clamped to `0..=1`.
fn push_alpha_layer(scene: &mut Scene, transform: kurbo::Affine, bounds: Option<Rect>, opacity: f32) {
    let alpha = if opacity.is_nan() {
        1.0
    } else {
        opacity.clamp(0.0, 1.0)
    };
    match bounds {
        Some(bounds) => scene.push_layer(
            Fill::NonZero,
            BlendMode::default(),
            alpha,
            transform,
            &to_kurbo_rect(bounds),
        ),
        None => {
            let e = UNBOUNDED_LAYER_EXTENT;
            let everything = kurbo::Rect::new(-e, -e, e, e);
            scene.push_layer(
                Fill::NonZero,
                BlendMode::default(),
                alpha,
                kurbo::Affine::IDENTITY,
                &everything,
            );
        }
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
