//! Decoding encoded bytes into [`DecodedImage`]s.

use std::io::Cursor;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Duration;

use image::codecs::bmp::BmpDecoder;
use image::codecs::gif::GifDecoder;
use image::codecs::jpeg::JpegDecoder;
use image::codecs::png::PngDecoder;
use image::codecs::webp::WebPDecoder;
use image::metadata::Orientation;
use image::{AnimationDecoder, DynamicImage, ImageDecoder, Limits};
use molt_paint::Image;

use crate::ImageError;
use crate::resize::{resize_rgba, target_size};

/// The most bytes of decoded RGBA8 pixels one call may produce, over all
/// frames together: 512 MiB, the `image` crate's default allocation limit.
///
/// Larger images, and animations whose frames add up to more, fail with
/// [`ImageError::LimitsExceeded`] instead of exhausting memory.
pub const MAX_DECODED_BYTES: u64 = 512 * 1024 * 1024;

/// An encoded image format this crate decodes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImageFormat {
    /// PNG, including 16-bit, grayscale, palette and animated PNG (APNG).
    Png,
    /// Baseline and progressive JPEG, with EXIF orientation applied.
    Jpeg,
    /// GIF, including animation.
    Gif,
    /// WebP: lossy, lossless, with alpha, and animated.
    WebP,
    /// Windows BMP.
    Bmp,
}

impl ImageFormat {
    /// The format whose signature `bytes` start with, if it is one of ours.
    pub fn detect(bytes: &[u8]) -> Option<Self> {
        match image::guess_format(bytes).ok()? {
            image::ImageFormat::Png => Some(Self::Png),
            image::ImageFormat::Jpeg => Some(Self::Jpeg),
            image::ImageFormat::Gif => Some(Self::Gif),
            image::ImageFormat::WebP => Some(Self::WebP),
            image::ImageFormat::Bmp => Some(Self::Bmp),
            _ => None,
        }
    }
}

/// How many times an animation repeats after it has played once.
///
/// Flutter's `Codec.repetitionCount`: [`Finite(0)`](Self::Finite) plays
/// once (and is what still images report), `Finite(n)` plays `n + 1` times,
/// [`Infinite`](Self::Infinite) loops forever.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LoopCount {
    /// Repeats this many times after the first play.
    Finite(u32),
    /// Loops forever.
    Infinite,
}

impl LoopCount {
    /// Flutter's integer form: the repeat count, or `-1` for forever.
    pub fn repetition_count(self) -> i64 {
        match self {
            Self::Finite(n) => i64::from(n),
            Self::Infinite => -1,
        }
    }

    /// From a "number of plays" field where zero means forever, as in WebP's
    /// `ANIM` chunk and APNG's `acTL` chunk.
    fn from_plays(plays: u32) -> Self {
        match plays {
            0 => Self::Infinite,
            n => Self::Finite(n - 1),
        }
    }
}

/// One frame of a [`DecodedImage`].
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    /// The whole canvas as it looks while this frame shows, with earlier
    /// frames and their disposal already composited in.
    pub image: Image,
    /// How long the frame shows, as stored in the file. Zero for still
    /// images. Not clamped: GIF delays of 0 or 10 ms stay as they are.
    pub delay: Duration,
}

/// A decoded image: one frame for still images, every frame for animations.
///
/// Every frame has the same size. `Send + Sync`, so it can be decoded on a
/// worker thread and shared.
#[derive(Clone, Debug, PartialEq)]
pub struct DecodedImage {
    /// The frames in display order. Never empty when returned by this crate.
    pub frames: Vec<Frame>,
    /// How often the animation repeats.
    pub loop_count: LoopCount,
    /// The format the bytes were in.
    pub format: ImageFormat,
}

impl DecodedImage {
    /// The first frame, the one to show for a still image.
    pub fn first_frame(&self) -> Option<&Image> {
        self.frames.first().map(|f| &f.image)
    }

    /// Whether there is more than one frame.
    pub fn is_animated(&self) -> bool {
        self.frames.len() > 1
    }

    /// Width in pixels, or zero without frames.
    pub fn width(&self) -> u32 {
        self.first_frame().map_or(0, Image::width)
    }

    /// Height in pixels, or zero without frames.
    pub fn height(&self) -> u32 {
        self.first_frame().map_or(0, Image::height)
    }

    /// Bytes of pixel data over all frames, what an
    /// [`ImageCache`](crate::ImageCache) charges for this image.
    pub fn byte_size(&self) -> usize {
        self.frames.iter().map(|f| f.image.data().len()).sum()
    }
}

/// Decodes `bytes` into straight-alpha RGBA8 frames.
///
/// The format is detected from the signature. Every pixel layout the
/// decoders produce (gray, gray with alpha, RGB, palette, 16 bits per
/// channel) is converted to 8-bit RGBA with straight alpha; 16-bit channels
/// are rounded to the nearest 8-bit value. None of the decoders produce
/// premultiplied alpha. An EXIF orientation (JPEG, and PNG or WebP with an
/// `eXIf` chunk) is applied, so the frames are upright. Animated GIF, APNG
/// and WebP give every frame composited onto the full canvas.
///
/// Color profiles are not applied: pixels are taken as sRGB.
///
/// # Errors
///
/// [`ImageError::UnknownFormat`] for unrecognized bytes, otherwise the
/// decoder's complaint. Never panics on malformed data.
pub fn decode(bytes: &[u8]) -> Result<DecodedImage, ImageError> {
    let format = ImageFormat::detect(bytes).ok_or(ImageError::UnknownFormat)?;
    guarded(format, || decode_format(format, bytes))
}

/// Decodes `bytes`, then scales every frame down to the target size, like
/// Flutter's `cacheWidth` and `cacheHeight` (`ResizeImage` with its default
/// `allowUpscaling: false`).
///
/// - Neither given: the decoded size.
/// - One given: the other follows the aspect ratio, rounded, at least 1.
/// - Both given: exactly that size, aspect ratio ignored.
///
/// A target larger than the image is first clamped to the image's size, so
/// this never scales up. Resampling is an exact area average in linear
/// light with premultiplied alpha (see [`resize`](crate::resize)).
///
/// # Errors
///
/// [`ImageError::InvalidTarget`] for a zero target, or what [`decode`]
/// returns.
pub fn decode_resized(
    bytes: &[u8],
    target_width: Option<u32>,
    target_height: Option<u32>,
) -> Result<DecodedImage, ImageError> {
    if target_width == Some(0) || target_height == Some(0) {
        return Err(ImageError::InvalidTarget);
    }
    let decoded = decode(bytes)?;
    let (width, height) = (decoded.width(), decoded.height());
    let (tw, th) = target_size(
        width,
        height,
        target_width.map(|w| w.min(width)),
        target_height.map(|h| h.min(height)),
    );
    if (tw, th) == (width, height) {
        return Ok(decoded);
    }
    let frames = decoded
        .frames
        .iter()
        .map(|frame| {
            let image = &frame.image;
            let pixels = resize_rgba(image.data(), image.width(), image.height(), tw, th);
            Ok(Frame {
                image: to_image(tw, th, pixels, decoded.format)?,
                delay: frame.delay,
            })
        })
        .collect::<Result<Vec<_>, ImageError>>()?;
    Ok(DecodedImage { frames, ..decoded })
}

/// The width and height `bytes` decode to, read from the headers without
/// decoding pixels.
///
/// Accounts for EXIF orientation the way [`decode`] does: a JPEG rotated
/// by a quarter turn reports its upright size.
///
/// # Errors
///
/// As for [`decode`], for anything wrong in the headers.
pub fn peek_size(bytes: &[u8]) -> Result<(u32, u32), ImageError> {
    let format = ImageFormat::detect(bytes).ok_or(ImageError::UnknownFormat)?;
    guarded(format, || {
        let err = |e: image::ImageError| ImageError::from_image(format, &e);
        let cursor = Cursor::new(bytes);
        let (size, orientation) = match format {
            ImageFormat::Png => header(PngDecoder::new(cursor).map_err(err)?),
            ImageFormat::Jpeg => header(JpegDecoder::new(cursor).map_err(err)?),
            ImageFormat::Gif => header(GifDecoder::new(cursor).map_err(err)?),
            ImageFormat::WebP => header(WebPDecoder::new(cursor).map_err(err)?),
            ImageFormat::Bmp => header(BmpDecoder::new(cursor).map_err(err)?),
        };
        let (w, h) = size;
        Ok(if swaps_axes(orientation) { (h, w) } else { (w, h) })
    })
}

/// A decoder's size and orientation.
fn header(mut decoder: impl ImageDecoder) -> ((u32, u32), Orientation) {
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    (decoder.dimensions(), orientation)
}

/// Whether `orientation` turns the image by a quarter turn.
fn swaps_axes(orientation: Orientation) -> bool {
    matches!(
        orientation,
        Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH
    )
}

/// Runs a decoder, turning a panic inside it into an error.
///
/// The decoders are meant never to panic on bad input. This is a backstop
/// so that one bug in a dependency cannot take the application down.
fn guarded<T>(format: ImageFormat, f: impl FnOnce() -> Result<T, ImageError>) -> Result<T, ImageError> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| {
        Err(ImageError::Decode {
            format,
            message: "decoder panicked".into(),
        })
    })
}

fn decode_format(format: ImageFormat, bytes: &[u8]) -> Result<DecodedImage, ImageError> {
    let err = |e: image::ImageError| ImageError::from_image(format, &e);
    let cursor = Cursor::new(bytes);
    match format {
        ImageFormat::Png => {
            let decoder = limited(format, PngDecoder::new(cursor).map_err(err)?)?;
            if decoder.is_apng().map_err(err)? {
                let plays = apng_plays(bytes);
                let apng = decoder.apng().map_err(err)?;
                decode_animation(
                    format,
                    apng,
                    plays.map_or(LoopCount::Infinite, LoopCount::from_plays),
                )
            } else {
                decode_still(format, decoder)
            }
        }
        ImageFormat::Jpeg => decode_still(format, limited(format, JpegDecoder::new(cursor).map_err(err)?)?),
        ImageFormat::Bmp => decode_still(format, limited(format, BmpDecoder::new(cursor).map_err(err)?)?),
        ImageFormat::Gif => {
            let loop_count = gif_loop_count(bytes);
            let decoder = limited(format, GifDecoder::new(cursor).map_err(err)?)?;
            decode_animation(format, decoder, loop_count)
        }
        ImageFormat::WebP => {
            let decoder = limited(format, WebPDecoder::new(cursor).map_err(err)?)?;
            if decoder.has_animation() {
                let loop_count = match decoder.loop_count() {
                    image::metadata::LoopCount::Infinite => LoopCount::Infinite,
                    image::metadata::LoopCount::Finite(n) => LoopCount::from_plays(n.get()),
                };
                decode_animation(format, decoder, loop_count)
            } else {
                decode_still(format, decoder)
            }
        }
    }
}

/// Applies the default allocation limit to `decoder`.
fn limited<D: ImageDecoder>(format: ImageFormat, mut decoder: D) -> Result<D, ImageError> {
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_DECODED_BYTES);
    decoder
        .set_limits(limits)
        .map_err(|e| ImageError::from_image(format, &e))?;
    Ok(decoder)
}

/// Decodes a single still image, upright.
fn decode_still(format: ImageFormat, mut decoder: impl ImageDecoder) -> Result<DecodedImage, ImageError> {
    let (w, h) = decoder.dimensions();
    if w == 0 || h == 0 {
        return Err(ImageError::Empty);
    }
    if u64::from(w) * u64::from(h) * 4 > MAX_DECODED_BYTES {
        return Err(ImageError::LimitsExceeded);
    }
    // A broken EXIF block should not stop the pixels from showing.
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(decoder).map_err(|e| ImageError::from_image(format, &e))?;
    image.apply_orientation(orientation);
    let rgba = image.into_rgba8();
    let (w, h) = rgba.dimensions();
    Ok(DecodedImage {
        frames: vec![Frame {
            image: to_image(w, h, rgba.into_raw(), format)?,
            delay: Duration::ZERO,
        }],
        loop_count: LoopCount::Finite(0),
        format,
    })
}

/// Decodes every frame of an animation, composited onto the full canvas.
fn decode_animation<'a>(
    format: ImageFormat,
    decoder: impl AnimationDecoder<'a>,
    loop_count: LoopCount,
) -> Result<DecodedImage, ImageError> {
    let mut frames = Vec::new();
    let mut total: u64 = 0;
    for frame in decoder.into_frames() {
        let frame = frame.map_err(|e| ImageError::from_image(format, &e))?;
        let (numer, denom) = frame.delay().numer_denom_ms();
        let delay = if denom == 0 {
            Duration::ZERO
        } else {
            Duration::from_micros(u64::from(numer) * 1000 / u64::from(denom))
        };
        let buffer = frame.into_buffer();
        let (w, h) = buffer.dimensions();
        if w == 0 || h == 0 {
            return Err(ImageError::Empty);
        }
        total += u64::from(w) * u64::from(h) * 4;
        if total > MAX_DECODED_BYTES {
            return Err(ImageError::LimitsExceeded);
        }
        frames.push(Frame {
            image: to_image(w, h, buffer.into_raw(), format)?,
            delay,
        });
    }
    if frames.is_empty() {
        return Err(ImageError::Empty);
    }
    let loop_count = if frames.len() == 1 {
        LoopCount::Finite(0)
    } else {
        loop_count
    };
    Ok(DecodedImage {
        frames,
        loop_count,
        format,
    })
}

/// Wraps decoded pixels.
fn to_image(width: u32, height: u32, pixels: Vec<u8>, format: ImageFormat) -> Result<Image, ImageError> {
    Image::new(width, height, pixels).map_err(|e| ImageError::Decode {
        format,
        message: e.to_string(),
    })
}

/// A GIF's loop count from its `NETSCAPE2.0` extension: no extension plays
/// once, a count of zero loops forever, `n` repeats `n` times.
///
/// The `image` crate folds "no extension" into "forever", which would make
/// one-shot GIFs loop, so this reads the extension with the `gif` crate,
/// skipping the pixel data.
fn gif_loop_count(bytes: &[u8]) -> LoopCount {
    let mut options = gif::DecodeOptions::new();
    options.skip_frame_decoding(true);
    let Ok(mut decoder) = options.read_info(bytes) else {
        return LoopCount::Finite(0);
    };
    while let Ok(Some(_)) = decoder.read_next_frame() {}
    match decoder.repeat() {
        gif::Repeat::Infinite => LoopCount::Infinite,
        gif::Repeat::Finite(n) => LoopCount::Finite(u32::from(n)),
    }
}

/// The `num_plays` field of an APNG's `acTL` chunk.
fn apng_plays(bytes: &[u8]) -> Option<u32> {
    let mut at = 8;
    while at + 8 <= bytes.len() {
        let len = u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?);
        let kind = bytes.get(at + 4..at + 8)?;
        if kind == b"acTL" {
            let plays = bytes.get(at + 12..at + 16)?;
            return Some(u32::from_be_bytes(plays.try_into().ok()?));
        }
        if kind == b"IDAT" {
            return None;
        }
        at = at.checked_add(12)?.checked_add(usize::try_from(len).ok()?)?;
    }
    None
}
