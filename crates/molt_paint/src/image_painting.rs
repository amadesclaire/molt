//! Painting images into rectangles: a port of Flutter's `paintImage`,
//! `ImageRepeat`, `ColorFilter.mode` and `DecorationImage`.

use molt_core::{Alignment, BoxFit, Color, Offset, Rect, Size, TextDirection, apply_box_fit};

use crate::{BlendMode, Canvas, FilterQuality, Image, Paint, Path};

/// How an image paints the part of its box it does not cover.
///
/// Mirrors Flutter's `ImageRepeat`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ImageRepeat {
    /// Tile the image in both directions until the box is covered.
    Repeat,
    /// Tile horizontally only.
    RepeatX,
    /// Tile vertically only.
    RepeatY,
    /// Paint the image once. The rest of the box stays unpainted.
    #[default]
    NoRepeat,
}

/// A color filter applied to an image as it is painted.
///
/// Only Flutter's `ColorFilter.mode` exists so far: every pixel of the
/// image (the destination) is combined with one color (the source) by a
/// blend mode. `ColorFilter::mode(color, BlendMode::SrcIn)` tints the
/// image's shape with the color; [`BlendMode::Modulate`] and
/// [`BlendMode::Multiply`] darken it by the color.
///
/// It is painted with plain canvas operations: the image is drawn into a
/// layer, then a rectangle of the color covering the drawn image is drawn
/// into that layer with the blend mode, then the layer is composited. For
/// pixels inside the drawn image rectangles that is exactly what a color
/// filter does. A backend that rewrites blend modes inside layers (see
/// `molt_vello`) may differ for a translucent filter color.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ColorFilter {
    /// Blends `color` (as the source) onto each image pixel (as the
    /// destination) with `blend_mode`.
    Mode {
        /// The color.
        color: Color,
        /// How it is combined with the image.
        blend_mode: BlendMode,
    },
}

impl ColorFilter {
    /// Flutter's `ColorFilter.mode(color, blendMode)`.
    pub const fn mode(color: Color, blend_mode: BlendMode) -> Self {
        Self::Mode { color, blend_mode }
    }
}

/// Everything about how [`paint_image`] paints, besides where and what.
///
/// The parameters of Flutter's `paintImage` after `canvas`, `rect` and
/// `image`, bundled so that callers can name only the ones they change.
/// [`Default`] gives Flutter's defaults.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImagePaintOptions {
    /// How the image is fitted into the box. `None` means
    /// [`BoxFit::ScaleDown`], or [`BoxFit::Fill`] with a `center_slice`, as
    /// in Flutter.
    pub fit: Option<BoxFit>,
    /// Where the fitted image goes in the box, and which part of the image
    /// is kept when it is cropped.
    pub alignment: Alignment,
    /// How the rest of the box is painted.
    pub repeat: ImageRepeat,
    /// The stretchable middle of a nine-patch image, in image pixels
    /// divided by `scale`. The corners keep their size, the edges stretch
    /// along one axis and the middle along both.
    pub center_slice: Option<Rect>,
    /// Image pixels per logical pixel: an image of 200 pixels at scale 2 is
    /// 100 logical pixels wide.
    pub scale: f64,
    /// Mirrors the painting about the vertical center line of the box.
    pub flip_horizontally: bool,
    /// Opacity, `0.0..=1.0`.
    pub opacity: f32,
    /// How the image is sampled when scaled. Flutter's default here is
    /// [`FilterQuality::Medium`].
    pub filter_quality: FilterQuality,
    /// A filter applied to the image's colors.
    pub color_filter: Option<ColorFilter>,
    /// How the painted image combines with what is below it.
    pub blend_mode: BlendMode,
    /// Whether image edges are anti-aliased. Flutter's default is false.
    pub anti_alias: bool,
}

impl ImagePaintOptions {
    /// Flutter's defaults: no fit given, centered, no repeat, no slice,
    /// scale 1, opaque, medium quality, no filter, source-over.
    pub const fn new() -> Self {
        Self {
            fit: None,
            alignment: Alignment::CENTER,
            repeat: ImageRepeat::NoRepeat,
            center_slice: None,
            scale: 1.0,
            flip_horizontally: false,
            opacity: 1.0,
            filter_quality: FilterQuality::Medium,
            color_filter: None,
            blend_mode: BlendMode::SrcOver,
            anti_alias: false,
        }
    }
}

impl Default for ImagePaintOptions {
    fn default() -> Self {
        Self::new()
    }
}

/// Paints `image` into `rect`, a port of Flutter's `paintImage`.
///
/// 1. The image size (divided by `scale`) is fitted into `rect` with
///    [`apply_box_fit`], which gives the part of the image to show and the
///    size to draw it at.
/// 2. Both are placed by `alignment`: the source rectangle within the image
///    and the destination rectangle within `rect` (with `alignment.x`
///    negated when flipping).
/// 3. Without repetition the source is drawn into the destination with one
///    [`DrawImageRect`](crate::DrawOp::DrawImageRect). With repetition the
///    canvas is clipped to `rect` and the destination is tiled across it
///    (Flutter's `_generateImageTileRects`), one draw per tile. Repetition
///    is skipped when the destination fills `rect` exactly.
/// 4. With a `center_slice`, the slice borders keep their size: the fit
///    applies to the image minus its borders and the box minus the same
///    borders, and each destination is drawn as a nine-patch: up to nine
///    draws, see [`nine_patch_rects`].
///
/// Flipping wraps the draws in a save, a mirror about the box's vertical
/// center line and a restore. Opacity, filter quality, blend mode and
/// anti-aliasing go on the image paint. A color filter puts the draws in a
/// layer (see [`ColorFilter`]); the opacity and blend mode then apply to
/// the layer.
///
/// Nothing is drawn for an empty `rect` or image.
pub fn paint_image(canvas: &mut Canvas, rect: Rect, image: &Image, options: &ImagePaintOptions) {
    if rect.is_empty() || image.width() == 0 || image.height() == 0 {
        return;
    }
    let Geometry {
        scale,
        input_size,
        source_size,
        destination,
        repeat,
    } = geometry(rect, image.size(), options);

    let tiles = if repeat == ImageRepeat::NoRepeat {
        vec![destination]
    } else {
        image_tile_rects(rect, destination, repeat)
    };

    let opacity = if options.opacity.is_nan() {
        1.0
    } else {
        options.opacity.clamp(0.0, 1.0)
    };
    let mut paint = Paint::fill(Color::BLACK.with_alpha(opacity));
    paint.filter_quality = options.filter_quality;
    paint.blend_mode = options.blend_mode;
    paint.anti_alias = options.anti_alias;

    // The area the draws cover, for the color filter's layer.
    let covered = tiles
        .iter()
        .copied()
        .reduce(Rect::expand_to_include)
        .unwrap_or(destination);
    let covered = if repeat == ImageRepeat::NoRepeat {
        covered
    } else {
        covered.intersect(rect)
    };
    if options.color_filter.is_some() {
        let layer_bounds = if options.flip_horizontally {
            mirror(covered, rect)
        } else {
            covered
        };
        canvas.save_layer_with_blend(Some(layer_bounds), opacity, options.blend_mode);
        paint = paint.with_color(Color::BLACK).with_blend_mode(BlendMode::SrcOver);
    }

    let need_save =
        options.center_slice.is_some() || repeat != ImageRepeat::NoRepeat || options.flip_horizontally;
    if need_save {
        canvas.save();
    }
    if repeat != ImageRepeat::NoRepeat {
        canvas.clip_rect(rect);
    }
    if options.flip_horizontally {
        let dx = -(rect.left + rect.width() / 2.0);
        canvas.translate(-dx, 0.0);
        canvas.scale(-1.0, 1.0);
        canvas.translate(dx, 0.0);
    }
    match options.center_slice {
        None => {
            let source = options
                .alignment
                .inscribe(source_size, Rect::from_origin_size(Offset::ZERO, input_size));
            for tile in &tiles {
                canvas.draw_image_rect(image, source, *tile, &paint);
            }
        }
        Some(slice) => {
            let center = scale_rect(slice, scale);
            for tile in &tiles {
                for (src, dst) in nine_patch_rects(image.size(), center, *tile, scale) {
                    canvas.draw_image_rect(image, src, dst, &paint);
                }
            }
        }
    }
    if let Some(ColorFilter::Mode { color, blend_mode }) = options.color_filter {
        canvas.draw_rect(covered, &Paint::fill(color).with_blend_mode(blend_mode));
    }
    if need_save {
        canvas.restore();
    }
    if options.color_filter.is_some() {
        canvas.restore();
    }
}

/// What [`paint_image`] works out before drawing.
struct Geometry {
    /// The effective scale.
    scale: f64,
    /// The image size in pixels, minus the slice borders.
    input_size: Size,
    /// The part of the image to draw, in pixels.
    source_size: Size,
    /// Where it goes, before tiling.
    destination: Rect,
    /// The repeat mode, `NoRepeat` when the destination fills the box.
    repeat: ImageRepeat,
}

/// The fitting and placing steps of Flutter's `paintImage`.
fn geometry(rect: Rect, image_size: Size, options: &ImagePaintOptions) -> Geometry {
    let scale = if options.scale > 0.0 && options.scale.is_finite() {
        options.scale
    } else {
        1.0
    };
    let mut output_size = rect.size();
    let mut input_size = image_size;
    let slice_border = options.center_slice.map(|slice| {
        let border = Size::new(
            input_size.width / scale - slice.width(),
            input_size.height / scale - slice.height(),
        );
        output_size = Size::new(
            output_size.width - border.width,
            output_size.height - border.height,
        );
        input_size = Size::new(
            input_size.width - border.width * scale,
            input_size.height - border.height * scale,
        );
        border
    });
    let fit = match (options.fit, options.center_slice) {
        // Flutter asserts these do not meet a center slice.
        (Some(BoxFit::None | BoxFit::Cover) | None, Some(_)) => BoxFit::Fill,
        (Some(fit), _) => fit,
        (None, None) => BoxFit::ScaleDown,
    };
    let fitted = apply_box_fit(fit, input_size / scale, output_size);
    let source_size = fitted.source * scale;
    let mut destination_size = fitted.destination;
    if let Some(border) = slice_border {
        output_size = Size::new(
            output_size.width + border.width,
            output_size.height + border.height,
        );
        destination_size = Size::new(
            destination_size.width + border.width,
            destination_size.height + border.height,
        );
    }
    let mut repeat = options.repeat;
    if repeat != ImageRepeat::NoRepeat && destination_size == output_size {
        repeat = ImageRepeat::NoRepeat;
    }

    let half_width_delta = (output_size.width - destination_size.width) / 2.0;
    let half_height_delta = (output_size.height - destination_size.height) / 2.0;
    let align_x = if options.flip_horizontally {
        -options.alignment.x
    } else {
        options.alignment.x
    };
    let dx = half_width_delta + align_x * half_width_delta;
    let dy = half_height_delta + options.alignment.y * half_height_delta;
    let destination = Rect::from_origin_size(rect.top_left() + Offset::new(dx, dy), destination_size);

    Geometry {
        scale,
        input_size,
        source_size,
        destination,
        repeat,
    }
}

/// `rect` mirrored about the vertical center line of `about`.
fn mirror(rect: Rect, about: Rect) -> Rect {
    let axis = about.left + about.right;
    Rect::from_ltrb(axis - rect.right, rect.top, axis - rect.left, rect.bottom)
}

fn scale_rect(rect: Rect, scale: f64) -> Rect {
    Rect::from_ltrb(
        rect.left * scale,
        rect.top * scale,
        rect.right * scale,
        rect.bottom * scale,
    )
}

/// The tiles covering `output` when `fundamental` is repeated as `repeat`
/// says, Flutter's `_generateImageTileRects`: column by column, each column
/// top to bottom.
///
/// The tiles are copies of `fundamental` shifted by whole multiples of its
/// size, from the one reaching the left (or top) edge of `output` to the
/// one reaching its right (or bottom) edge. An axis that does not repeat
/// keeps the one position.
pub fn image_tile_rects(output: Rect, fundamental: Rect, repeat: ImageRepeat) -> Vec<Rect> {
    let stride_x = fundamental.width();
    let stride_y = fundamental.height();
    let span = |start: f64, end: f64, stride: f64| -> (i64, i64) {
        if stride > 0.0 && stride.is_finite() {
            (to_i64((start / stride).floor()), to_i64((end / stride).ceil()))
        } else {
            (0, 0)
        }
    };
    let (start_x, stop_x) = if matches!(repeat, ImageRepeat::Repeat | ImageRepeat::RepeatX) {
        span(
            output.left - fundamental.left,
            output.right - fundamental.right,
            stride_x,
        )
    } else {
        (0, 0)
    };
    let (start_y, stop_y) = if matches!(repeat, ImageRepeat::Repeat | ImageRepeat::RepeatY) {
        span(
            output.top - fundamental.top,
            output.bottom - fundamental.bottom,
            stride_y,
        )
    } else {
        (0, 0)
    };
    let mut tiles = Vec::new();
    for i in start_x..=stop_x {
        for j in start_y..=stop_y {
            tiles.push(fundamental.shift(Offset::new(to_f64(i) * stride_x, to_f64(j) * stride_y)));
        }
    }
    tiles
}

/// Saturating conversion for tile indices. Tile counts are tiny in
/// practice; absurd ones are clamped to a range that still terminates.
#[allow(clippy::cast_possible_truncation)]
fn to_i64(v: f64) -> i64 {
    if v.is_nan() {
        0
    } else {
        v.clamp(-1.0e6, 1.0e6) as i64
    }
}

#[allow(clippy::cast_precision_loss)]
fn to_f64(v: i64) -> f64 {
    v as f64
}

/// The source and destination rectangles of a nine-patch draw, Skia's
/// `drawImageNine` as Flutter's `paintImage` uses it.
///
/// `center` is the stretchable middle of the image, in image pixels;
/// `image_size` is in image pixels; `dst` is in logical pixels and `scale`
/// is image pixels per logical pixel. The image is cut into a 3x3 grid
/// along the edges of `center`. The corners are drawn at their own size
/// (divided by `scale`), the top and bottom edges stretch horizontally,
/// the left and right edges vertically and the middle both ways. When
/// `dst` is too small for the fixed borders along an axis, the borders
/// shrink in proportion and the middle disappears, as in Skia.
///
/// Pieces that are empty in the source or the destination are left out,
/// so there are at most nine, in rows from the top, each row left to right.
pub fn nine_patch_rects(image_size: Size, center: Rect, dst: Rect, scale: f64) -> Vec<(Rect, Rect)> {
    let center = center.intersect(Rect::from_origin_size(Offset::ZERO, image_size));
    let axis = |len: f64, start: f64, end: f64, d0: f64, d1: f64| -> ([f64; 4], [f64; 4]) {
        let src = [0.0, start, end, len];
        let lead = start / scale;
        let trail = (len - end) / scale;
        let available = d1 - d0;
        let fixed = lead + trail;
        let (lead, trail) = if fixed > available && fixed > 0.0 {
            let k = available.max(0.0) / fixed;
            (lead * k, trail * k)
        } else {
            (lead, trail)
        };
        (src, [d0, d0 + lead, d1 - trail, d1])
    };
    let (sx, dx) = axis(image_size.width, center.left, center.right, dst.left, dst.right);
    let (sy, dy) = axis(image_size.height, center.top, center.bottom, dst.top, dst.bottom);
    let mut out = Vec::with_capacity(9);
    for row in 0..3 {
        for col in 0..3 {
            let src = Rect::from_ltrb(sx[col], sy[row], sx[col + 1], sy[row + 1]);
            let d = Rect::from_ltrb(dx[col], dy[row], dx[col + 1], dy[row + 1]);
            if src.width() > 0.0 && src.height() > 0.0 && d.width() > 0.0 && d.height() > 0.0 {
                out.push((src, d));
            }
        }
    }
    out
}

/// An image painted as part of a [`BoxDecoration`](crate::BoxDecoration):
/// Flutter's `DecorationImage`.
///
/// The fields are [`paint_image`]'s options, plus
/// `match_text_direction`, which flips the image in right-to-left text.
#[derive(Clone, Debug, PartialEq)]
pub struct DecorationImage {
    /// The image.
    pub image: Image,
    /// How the image is fitted into the box. `None` means
    /// [`BoxFit::ScaleDown`], or [`BoxFit::Fill`] with a `center_slice`.
    pub fit: Option<BoxFit>,
    /// Where the image goes in the box.
    pub alignment: Alignment,
    /// The stretchable middle of a nine-patch image.
    pub center_slice: Option<Rect>,
    /// How the rest of the box is painted.
    pub repeat: ImageRepeat,
    /// Whether to mirror the image in right-to-left text.
    pub match_text_direction: bool,
    /// Image pixels per logical pixel.
    pub scale: f64,
    /// Opacity, `0.0..=1.0`.
    pub opacity: f32,
    /// How the image is sampled when scaled.
    pub filter_quality: FilterQuality,
    /// A filter applied to the image's colors.
    pub color_filter: Option<ColorFilter>,
}

impl DecorationImage {
    /// An image with Flutter's `DecorationImage` defaults: no fit given,
    /// centered, no slice, no repeat, scale 1, opaque, medium quality.
    pub const fn new(image: Image) -> Self {
        Self {
            image,
            fit: None,
            alignment: Alignment::CENTER,
            center_slice: None,
            repeat: ImageRepeat::NoRepeat,
            match_text_direction: false,
            scale: 1.0,
            opacity: 1.0,
            filter_quality: FilterQuality::Medium,
            color_filter: None,
        }
    }

    /// Returns a copy with a different fit.
    pub const fn with_fit(mut self, fit: BoxFit) -> Self {
        self.fit = Some(fit);
        self
    }

    /// Returns a copy with a different alignment.
    pub const fn with_alignment(mut self, alignment: Alignment) -> Self {
        self.alignment = alignment;
        self
    }

    /// Returns a copy with a different repeat mode.
    pub const fn with_repeat(mut self, repeat: ImageRepeat) -> Self {
        self.repeat = repeat;
        self
    }

    /// Returns a copy painted as a nine-patch around `center_slice`.
    pub const fn with_center_slice(mut self, center_slice: Rect) -> Self {
        self.center_slice = Some(center_slice);
        self
    }

    /// Returns a copy with a different opacity.
    pub const fn with_opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self
    }

    /// Returns a copy with a color filter.
    pub const fn with_color_filter(mut self, filter: ColorFilter) -> Self {
        self.color_filter = Some(filter);
        self
    }

    /// The [`paint_image`] options this image paints with.
    pub fn options(&self, flip_horizontally: bool) -> ImagePaintOptions {
        ImagePaintOptions {
            fit: self.fit,
            alignment: self.alignment,
            repeat: self.repeat,
            center_slice: self.center_slice,
            scale: self.scale,
            flip_horizontally,
            opacity: self.opacity,
            filter_quality: self.filter_quality,
            color_filter: self.color_filter,
            ..ImagePaintOptions::new()
        }
    }

    /// Paints the image into `rect`, clipped to `clip_path` if given:
    /// Flutter's `DecorationImagePainter.paint`.
    ///
    /// The image is flipped when `match_text_direction` is set and
    /// `text_direction` is right-to-left. Flutter asserts a direction is
    /// given then; here a missing one means no flip.
    pub fn paint(
        &self,
        canvas: &mut Canvas,
        rect: Rect,
        clip_path: Option<&Path>,
        text_direction: Option<TextDirection>,
    ) {
        let flip = self.match_text_direction && text_direction == Some(TextDirection::Rtl);
        if let Some(path) = clip_path {
            canvas.save();
            canvas.clip_path(path);
        }
        paint_image(canvas, rect, &self.image, &self.options(flip));
        if clip_path.is_some() {
            canvas.restore();
        }
    }
}

#[cfg(test)]
mod tests;
