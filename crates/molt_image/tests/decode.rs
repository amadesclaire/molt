//! Decoding, resizing, caching and loading, on fixtures encoded in the test
//! with the same crates that decode them (or by hand).

// Fixture helpers outside `#[test]` functions unwrap too.
#![allow(clippy::unwrap_used, reason = "fixture helpers fail the test on bad input")]

use std::borrow::Cow;
use std::sync::Arc;
use std::time::Duration;

use image::codecs::bmp::BmpEncoder;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::codecs::webp::WebPEncoder;
use image::{ExtendedColorType, ImageEncoder};
use molt_image::{
    DecodedImage, ImageCache, ImageError, ImageFormat, ImageSource, LoopCount, decode, decode_resized,
    peek_size, resize,
};
use molt_paint::Image;

// ---------------------------------------------------------------- fixtures

fn png(width: u32, height: u32, color: ExtendedColorType, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    PngEncoder::new(&mut out)
        .write_image(data, width, height, color)
        .unwrap();
    out
}

fn png_rgba(width: u32, height: u32, data: &[u8]) -> Vec<u8> {
    png(width, height, ExtendedColorType::Rgba8, data)
}

fn jpeg(width: u32, height: u32, rgb: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, 100)
        .write_image(rgb, width, height, ExtendedColorType::Rgb8)
        .unwrap();
    out
}

/// A 2x2 RGBA test pattern: red, green / blue, 50% white.
const PATTERN: [u8; 16] = [
    255, 0, 0, 255, 0, 255, 0, 255, //
    0, 0, 255, 255, 255, 255, 255, 128,
];

/// A `w` x `h` checkerboard of 1-pixel black and white squares.
fn checker(w: u32, h: u32) -> Vec<u8> {
    let mut data = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let v = if (x + y) % 2 == 0 { 0 } else { 255 };
            data.extend_from_slice(&[v, v, v, 255]);
        }
    }
    data
}

fn pixel(image: &Image, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * image.width() + x) * 4) as usize;
    image.data()[i..i + 4].try_into().unwrap()
}

fn only_frame(decoded: &DecodedImage) -> &Image {
    assert_eq!(decoded.frames.len(), 1);
    assert_eq!(decoded.loop_count, LoopCount::Finite(0));
    assert_eq!(decoded.frames[0].delay, Duration::ZERO);
    decoded.first_frame().unwrap()
}

fn assert_close(actual: [u8; 4], expected: [u8; 4], tolerance: u8) {
    for c in 0..4 {
        assert!(
            actual[c].abs_diff(expected[c]) <= tolerance,
            "{actual:?} vs {expected:?} (±{tolerance})"
        );
    }
}

// ------------------------------------------------------------------- PNG

#[test]
fn png_rgba_round_trips_straight_alpha() {
    let decoded = decode(&png_rgba(2, 2, &PATTERN)).unwrap();
    assert_eq!(decoded.format, ImageFormat::Png);
    assert!(!decoded.is_animated());
    let image = only_frame(&decoded);
    assert_eq!((image.width(), image.height()), (2, 2));
    assert_eq!(&image.data()[..], &PATTERN[..]);
    // The 50% white pixel stays white with alpha 128: not premultiplied.
    assert_eq!(pixel(image, 1, 1), [255, 255, 255, 128]);
}

#[test]
fn png_16_bit_rounds_to_nearest_8_bit() {
    let samples: [u16; 8] = [0xFFFF, 0x8080, 0x1234, 0x0000, 0x0080, 0x7F80, 0xFF7F, 0x8000];
    let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_ne_bytes()).collect();
    let decoded = decode(&png(2, 1, ExtendedColorType::Rgba16, &bytes)).unwrap();
    let image = only_frame(&decoded);
    let expected: Vec<u8> = samples
        .iter()
        .map(|&s| u8::try_from((u32::from(s) * 255 + 32767) / 65535).unwrap())
        .collect();
    assert_eq!(&image.data()[..], &expected[..]);
    assert_eq!(&image.data()[..4], &[255, 128, 18, 0]);
}

#[test]
fn png_grayscale_expands_to_rgba() {
    let gray = decode(&png(2, 1, ExtendedColorType::L8, &[10, 200])).unwrap();
    assert_eq!(
        &only_frame(&gray).data()[..],
        &[10, 10, 10, 255, 200, 200, 200, 255]
    );
    let gray_alpha = decode(&png(1, 1, ExtendedColorType::La8, &[77, 128])).unwrap();
    assert_eq!(&only_frame(&gray_alpha).data()[..], &[77, 77, 77, 128]);
    let rgb = decode(&png(1, 1, ExtendedColorType::Rgb8, &[1, 2, 3])).unwrap();
    assert_eq!(&only_frame(&rgb).data()[..], &[1, 2, 3, 255]);
}

#[test]
fn png_palette_with_transparency() {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, 3, 1);
        encoder.set_color(png::ColorType::Indexed);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_palette(vec![255, 0, 0, 0, 255, 0, 0, 0, 255]);
        // Entry 1 is half transparent, entry 2 has no tRNS entry: opaque.
        encoder.set_trns(vec![255, 128]);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[2, 1, 0]).unwrap();
    }
    let decoded = decode(&out).unwrap();
    assert_eq!(
        &only_frame(&decoded).data()[..],
        &[0, 0, 255, 255, 0, 255, 0, 128, 255, 0, 0, 255]
    );
}

#[test]
fn apng_frames_and_plays() {
    // Two 1x1 frames: red for 100 ms, then green for 250 ms, played 3 times.
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, 1, 1);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_animated(2, 3).unwrap();
        let mut writer = encoder.write_header().unwrap();
        writer.set_frame_delay(1, 10).unwrap();
        writer.write_image_data(&[255, 0, 0, 255]).unwrap();
        writer.set_frame_delay(1, 4).unwrap();
        writer.write_image_data(&[0, 255, 0, 255]).unwrap();
    }
    let decoded = decode(&out).unwrap();
    assert_eq!(decoded.format, ImageFormat::Png);
    assert_eq!(decoded.frames.len(), 2);
    assert_eq!(decoded.loop_count, LoopCount::Finite(2), "3 plays = 2 repeats");
    assert_eq!(decoded.frames[0].delay, Duration::from_millis(100));
    assert_eq!(decoded.frames[1].delay, Duration::from_millis(250));
    assert_eq!(pixel(&decoded.frames[0].image, 0, 0), [255, 0, 0, 255]);
    assert_eq!(pixel(&decoded.frames[1].image, 0, 0), [0, 255, 0, 255]);
}

// ------------------------------------------------------------------ JPEG

#[test]
fn jpeg_decodes_opaque_colors() {
    let rgb: Vec<u8> = [200u8, 40, 90].repeat(64);
    let decoded = decode(&jpeg(8, 8, &rgb)).unwrap();
    assert_eq!(decoded.format, ImageFormat::Jpeg);
    let image = only_frame(&decoded);
    assert_eq!((image.width(), image.height()), (8, 8));
    for y in 0..8 {
        for x in 0..8 {
            assert_close(pixel(image, x, y), [200, 40, 90, 255], 3);
        }
    }
}

/// `jpeg` with an EXIF APP1 segment holding `orientation`, right after SOI.
fn with_exif_orientation(jpeg: &[u8], orientation: u8) -> Vec<u8> {
    let mut tiff = Vec::new();
    tiff.extend_from_slice(b"MM\0\x2a\0\0\0\x08"); // big endian, IFD at 8
    tiff.extend_from_slice(&[0, 1]); // one entry
    tiff.extend_from_slice(&[0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, orientation, 0, 0]);
    tiff.extend_from_slice(&[0, 0, 0, 0]); // no next IFD
    let mut payload = b"Exif\0\0".to_vec();
    payload.extend_from_slice(&tiff);
    let len = u16::try_from(payload.len() + 2).unwrap();
    let mut out = jpeg[..2].to_vec();
    out.extend_from_slice(&[0xFF, 0xE1]);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(&payload);
    out.extend_from_slice(&jpeg[2..]);
    out
}

#[test]
fn jpeg_exif_orientation_is_applied() {
    // 16x8: left half red, right half blue.
    let mut rgb = Vec::new();
    for _y in 0..8 {
        for x in 0..16 {
            rgb.extend_from_slice(if x < 8 { &[255, 0, 0] } else { &[0, 0, 255] });
        }
    }
    let plain = jpeg(16, 8, &rgb);
    assert_eq!(peek_size(&plain).unwrap(), (16, 8));
    // Orientation 6: the stored image must be turned 90 degrees clockwise
    // to display, so the left (red) half ends up on top.
    let rotated = with_exif_orientation(&plain, 6);
    assert_eq!(peek_size(&rotated).unwrap(), (8, 16));
    let decoded = decode(&rotated).unwrap();
    let image = only_frame(&decoded);
    assert_eq!((image.width(), image.height()), (8, 16));
    assert_close(pixel(image, 4, 2), [255, 0, 0, 255], 8);
    assert_close(pixel(image, 4, 13), [0, 0, 255, 255], 8);
    // Orientation 3: upside down, so red ends up on the right.
    let flipped = decode(&with_exif_orientation(&plain, 3)).unwrap();
    let image = only_frame(&flipped);
    assert_eq!((image.width(), image.height()), (16, 8));
    assert_close(pixel(image, 13, 4), [255, 0, 0, 255], 8);
    assert_close(pixel(image, 2, 4), [0, 0, 255, 255], 8);
}

// ------------------------------------------------------------------- GIF

const RED_I: u8 = 0;
const GREEN_I: u8 = 1;

/// A 4x4 GIF: frame 1 fills the canvas red for 100 ms and is disposed with
/// `dispose`; frame 2 paints a green 2x2 square at (1, 1) for 200 ms.
fn two_frame_gif(dispose: gif::DisposalMethod, repeat: Option<gif::Repeat>) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let palette = [255, 0, 0, 0, 255, 0];
        let mut encoder = gif::Encoder::new(&mut out, 4, 4, &palette).unwrap();
        if let Some(repeat) = repeat {
            encoder.set_repeat(repeat).unwrap();
        }
        let first = gif::Frame {
            width: 4,
            height: 4,
            delay: 10,
            dispose,
            buffer: Cow::Owned(vec![RED_I; 16]),
            ..gif::Frame::default()
        };
        encoder.write_frame(&first).unwrap();
        let second = gif::Frame {
            left: 1,
            top: 1,
            width: 2,
            height: 2,
            delay: 20,
            dispose: gif::DisposalMethod::Keep,
            buffer: Cow::Owned(vec![GREEN_I; 4]),
            ..gif::Frame::default()
        };
        encoder.write_frame(&second).unwrap();
    }
    out
}

fn inside_square(x: u32, y: u32) -> bool {
    (1..3).contains(&x) && (1..3).contains(&y)
}

#[test]
fn gif_frames_delays_and_keep_disposal() {
    let bytes = two_frame_gif(gif::DisposalMethod::Keep, Some(gif::Repeat::Finite(3)));
    let decoded = decode(&bytes).unwrap();
    assert_eq!(decoded.format, ImageFormat::Gif);
    assert!(decoded.is_animated());
    assert_eq!(decoded.frames.len(), 2);
    assert_eq!(decoded.loop_count, LoopCount::Finite(3));
    assert_eq!(decoded.frames[0].delay, Duration::from_millis(100));
    assert_eq!(decoded.frames[1].delay, Duration::from_millis(200));
    let (first, second) = (&decoded.frames[0].image, &decoded.frames[1].image);
    assert_eq!((second.width(), second.height()), (4, 4), "full canvas");
    for y in 0..4 {
        for x in 0..4 {
            assert_eq!(pixel(first, x, y), [255, 0, 0, 255]);
            let expected = if inside_square(x, y) {
                [0, 255, 0, 255]
            } else {
                [255, 0, 0, 255]
            };
            assert_eq!(pixel(second, x, y), expected, "({x}, {y})");
        }
    }
}

#[test]
fn gif_background_disposal_clears_to_transparent() {
    let bytes = two_frame_gif(gif::DisposalMethod::Background, Some(gif::Repeat::Infinite));
    let decoded = decode(&bytes).unwrap();
    assert_eq!(decoded.loop_count, LoopCount::Infinite);
    let second = &decoded.frames[1].image;
    for y in 0..4 {
        for x in 0..4 {
            let expected = if inside_square(x, y) {
                [0, 255, 0, 255]
            } else {
                [0, 0, 0, 0]
            };
            assert_eq!(pixel(second, x, y), expected, "({x}, {y})");
        }
    }
}

#[test]
fn gif_without_loop_extension_plays_once() {
    let bytes = two_frame_gif(gif::DisposalMethod::Keep, None);
    assert_eq!(decode(&bytes).unwrap().loop_count, LoopCount::Finite(0));
    assert_eq!(LoopCount::Finite(0).repetition_count(), 0);
    assert_eq!(LoopCount::Infinite.repetition_count(), -1);
}

// ------------------------------------------------------------- WebP, BMP

fn webp_lossless(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    WebPEncoder::new_lossless(&mut out)
        .write_image(rgba, width, height, ExtendedColorType::Rgba8)
        .unwrap();
    out
}

#[test]
fn webp_lossless_keeps_straight_alpha() {
    let decoded = decode(&webp_lossless(2, 2, &PATTERN)).unwrap();
    assert_eq!(decoded.format, ImageFormat::WebP);
    assert_eq!(&only_frame(&decoded).data()[..], &PATTERN[..]);
}

fn bmp(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    BmpEncoder::new(&mut out)
        .write_image(rgba, width, height, ExtendedColorType::Rgba8)
        .unwrap();
    out
}

#[test]
fn bmp_round_trips() {
    let decoded = decode(&bmp(2, 2, &PATTERN)).unwrap();
    assert_eq!(decoded.format, ImageFormat::Bmp);
    assert_eq!(&only_frame(&decoded).data()[..], &PATTERN[..]);
}

// ------------------------------------------------------- errors, fuzzing

fn assert_clean_error(result: &Result<DecodedImage, ImageError>, what: &str) {
    if let Err(ImageError::Decode { message, .. }) = result {
        assert_ne!(message, "decoder panicked", "{what}");
    }
}

/// No prefix of `bytes` makes a decoder panic (the panic backstop is not
/// hit), every prefix shorter than `needed` bytes is an error, and the
/// whole of `bytes` decodes.
fn assert_truncations_fail_cleanly(bytes: &[u8], needed: usize) {
    for len in 0..bytes.len() {
        let result = decode(&bytes[..len]);
        assert!(len >= needed || result.is_err(), "prefix of {len} bytes decoded");
        assert_clean_error(&result, &format!("prefix {len}"));
        let peeked = peek_size(&bytes[..len]);
        if let Err(ImageError::Decode { message, .. }) = &peeked {
            assert_ne!(message, "decoder panicked");
        }
    }
    assert!(decode(bytes).is_ok());
}

#[test]
fn truncated_png_never_panics() {
    // The decoder accepts a PNG whose final IEND chunk (12 bytes) is cut.
    let bytes = png_rgba(2, 2, &PATTERN);
    assert_truncations_fail_cleanly(&bytes, bytes.len() - 12);
}

#[test]
fn truncated_jpeg_never_panics() {
    // zune-jpeg fills a missing tail of entropy-coded data with gray, as
    // libjpeg does, so prefixes past the headers may still decode. Only
    // check that nothing panics.
    let bytes = jpeg(8, 8, &[90u8, 120, 200].repeat(64));
    for len in 0..bytes.len() {
        assert_clean_error(&decode(&bytes[..len]), &format!("prefix {len}"));
        let _ = peek_size(&bytes[..len]);
    }
    for len in 0..100 {
        assert!(decode(&bytes[..len]).is_err(), "header prefix {len} decoded");
    }
}

#[test]
fn truncated_gif_and_webp_never_panic() {
    let gif = two_frame_gif(gif::DisposalMethod::Background, None);
    for len in 0..gif.len() {
        assert_clean_error(&decode(&gif[..len]), &format!("gif prefix {len}"));
    }
    let webp = webp_lossless(2, 2, &PATTERN);
    // The last byte of this lossless bitstream holds only padding bits.
    assert_truncations_fail_cleanly(&webp, webp.len() - 1);
    // A BMP is complete once its 16 bytes of pixel rows are.
    let bmp = bmp(2, 2, &PATTERN);
    let offset = usize::from(u16::from_le_bytes([bmp[10], bmp[11]]));
    assert_truncations_fail_cleanly(&bmp, offset + 16);
}

#[test]
fn garbage_is_an_error() {
    assert_eq!(decode(&[]), Err(ImageError::UnknownFormat));
    assert_eq!(decode(b"definitely not an image"), Err(ImageError::UnknownFormat));
    assert_eq!(peek_size(b"nope"), Err(ImageError::UnknownFormat));
    // Valid signatures followed by noise.
    let mut state = 0x1234_5678_u32;
    let mut noise = |n: usize| -> Vec<u8> {
        (0..n)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                state.to_le_bytes()[0]
            })
            .collect()
    };
    let signatures: [&[u8]; 5] = [
        b"\x89PNG\r\n\x1a\n",
        b"\xFF\xD8\xFF",
        b"GIF89a",
        b"RIFF\x20\0\0\0WEBPVP8 ",
        b"BM",
    ];
    for signature in signatures {
        for n in [0, 1, 16, 100, 1000] {
            let mut bytes = signature.to_vec();
            bytes.extend(noise(n));
            let result = decode(&bytes);
            assert_clean_error(&result, "noise");
            assert!(result.is_err() || ImageFormat::detect(&bytes) == Some(ImageFormat::Jpeg));
        }
    }
    // Flipping bytes of a valid PNG one at a time never panics.
    let valid = png_rgba(2, 2, &PATTERN);
    for i in 0..valid.len() {
        let mut bytes = valid.clone();
        bytes[i] ^= 0xA5;
        assert_clean_error(&decode(&bytes), &format!("flipped byte {i}"));
    }
}

#[test]
fn huge_declared_size_is_refused_without_allocating() {
    // A PNG header claiming 100000 x 100000 pixels, nothing after it.
    let mut bytes = png_rgba(1, 1, &[0, 0, 0, 0]);
    bytes[16..20].copy_from_slice(&100_000u32.to_be_bytes());
    bytes[20..24].copy_from_slice(&100_000u32.to_be_bytes());
    let result = decode(&bytes);
    assert!(result.is_err());
    assert_clean_error(&result, "huge");
}

// ------------------------------------------------------------- peek_size

#[test]
fn peek_size_reads_headers_of_every_format() {
    assert_eq!(peek_size(&png_rgba(2, 2, &PATTERN)).unwrap(), (2, 2));
    assert_eq!(peek_size(&jpeg(16, 8, &[0u8; 16 * 8 * 3])).unwrap(), (16, 8));
    assert_eq!(
        peek_size(&two_frame_gif(gif::DisposalMethod::Keep, None)).unwrap(),
        (4, 4)
    );
    assert_eq!(peek_size(&webp_lossless(2, 2, &PATTERN)).unwrap(), (2, 2));
    assert_eq!(peek_size(&bmp(2, 2, &PATTERN)).unwrap(), (2, 2));
    // The pixel data is not needed: a PNG cut just after its IDAT chunk
    // header still reports its size.
    let full = png_rgba(3, 5, &[7u8; 60]);
    let idat = full.windows(4).position(|w| w == b"IDAT").unwrap();
    assert_eq!(peek_size(&full[..idat + 4]).unwrap(), (3, 5));
    assert!(decode(&full[..idat + 4]).is_err());
}

// ---------------------------------------------------------------- resize

#[test]
fn halving_a_checkerboard_gives_linear_mid_gray() {
    let bytes = png_rgba(8, 6, &checker(8, 6));
    let decoded = decode_resized(&bytes, Some(4), None).unwrap();
    let image = only_frame(&decoded);
    assert_eq!((image.width(), image.height()), (4, 3));
    // Linear 0.5 encodes to sRGB 187.5..., which rounds to 188.
    for chunk in image.data().as_chunks::<4>().0 {
        assert_eq!(*chunk, [188, 188, 188, 255]);
    }
    // Height only, and both.
    let by_height = decode_resized(&bytes, None, Some(3)).unwrap();
    assert_eq!((by_height.width(), by_height.height()), (4, 3));
    let both = decode_resized(&bytes, Some(2), Some(3)).unwrap();
    assert_eq!((both.width(), both.height()), (2, 3));
    assert!(
        both.frames[0]
            .image
            .data()
            .as_chunks::<4>()
            .0
            .iter()
            .all(|&c| c == [188, 188, 188, 255])
    );
}

#[test]
fn resize_never_upscales_and_rejects_zero() {
    let bytes = png_rgba(2, 2, &PATTERN);
    let same = decode_resized(&bytes, Some(100), None).unwrap();
    assert_eq!((same.width(), same.height()), (2, 2));
    assert_eq!(&same.frames[0].image.data()[..], &PATTERN[..]);
    let clamped = decode_resized(&bytes, Some(100), Some(1)).unwrap();
    assert_eq!((clamped.width(), clamped.height()), (2, 1));
    assert_eq!(
        decode_resized(&bytes, Some(0), None),
        Err(ImageError::InvalidTarget)
    );
    let image = Image::new(1, 1, vec![0u8; 4]).unwrap();
    assert_eq!(resize(&image, 0, 1), Err(ImageError::InvalidTarget));
}

#[test]
fn resize_averages_alpha_with_premultiplied_color() {
    // Opaque white next to fully transparent black: the average is white
    // at half alpha, not gray.
    let image = Image::new(2, 1, vec![255u8, 255, 255, 255, 0, 0, 0, 0]).unwrap();
    let half = resize(&image, 1, 1).unwrap();
    assert_eq!(&half.data()[..], &[255, 255, 255, 128]);
}

#[test]
fn resize_applies_to_every_animation_frame() {
    let bytes = two_frame_gif(gif::DisposalMethod::Keep, Some(gif::Repeat::Infinite));
    let decoded = decode_resized(&bytes, Some(2), None).unwrap();
    assert_eq!(decoded.frames.len(), 2);
    assert_eq!(decoded.loop_count, LoopCount::Infinite);
    assert_eq!(decoded.frames[1].delay, Duration::from_millis(200));
    // Each 2x2 block of frame 2 holds one green pixel and three red ones.
    let p = pixel(&decoded.frames[1].image, 0, 0);
    assert_eq!(p[3], 255);
    assert!(p[0] > p[1] && p[1] > 100, "{p:?}");
}

// ----------------------------------------------------------------- cache

#[test]
fn cache_charges_pixel_bytes_and_evicts_oldest() {
    let small = Arc::new(decode(&png_rgba(2, 2, &PATTERN)).unwrap());
    let big = Arc::new(decode(&png_rgba(8, 6, &checker(8, 6))).unwrap());
    assert_eq!(small.byte_size(), 16);
    assert_eq!(big.byte_size(), 192);
    let gif = Arc::new(decode(&two_frame_gif(gif::DisposalMethod::Keep, None)).unwrap());
    assert_eq!(gif.byte_size(), 2 * 64);

    let mut cache: ImageCache<ImageSource> = ImageCache::with_limits(10, 220);
    let key = |n: u8| ImageSource::Memory(Arc::from(vec![n]));
    cache.insert(key(1), Arc::clone(&small));
    cache.insert(key(2), Arc::clone(&big));
    assert_eq!(cache.current_size_bytes(), 208);
    assert!(Arc::ptr_eq(&cache.get(&key(1)).unwrap(), &small));
    cache.insert(key(3), Arc::clone(&small));
    // 224 > 220: the least recently used, the big one, goes.
    assert!(!cache.contains_key(&key(2)));
    assert_eq!(cache.current_size_bytes(), 32);
    assert_eq!(
        cache.keys_by_recency().cloned().collect::<Vec<_>>(),
        [key(1), key(3)]
    );
}

// ---------------------------------------------------------------- source

#[test]
fn image_source_loads_memory_and_files() {
    let bytes = png_rgba(2, 2, &PATTERN);
    let memory = ImageSource::from(bytes.clone());
    assert_eq!(&memory.load().unwrap().frames[0].image.data()[..], &PATTERN[..]);

    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("molt_image_source.png");
    std::fs::write(&path, &bytes).unwrap();
    let file = ImageSource::File(path.clone());
    assert_eq!(&file.bytes().unwrap()[..], &bytes[..]);
    let loaded = file.load_resized(Some(1), None).unwrap();
    assert_eq!((loaded.width(), loaded.height()), (1, 1));
    std::fs::remove_file(&path).unwrap();

    let Err(ImageError::Io { kind, path: p, .. }) = file.load() else {
        panic!("expected an I/O error");
    };
    assert_eq!(kind, std::io::ErrorKind::NotFound);
    assert_eq!(p, path);
}

#[test]
fn decoded_images_are_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<DecodedImage>();
    assert_send_sync::<ImageSource>();
    assert_send_sync::<ImageError>();
    assert_send_sync::<ImageCache<ImageSource>>();
    // And decoding works on another thread.
    let bytes = png_rgba(2, 2, &PATTERN);
    let decoded = std::thread::spawn(move || decode(&bytes))
        .join()
        .unwrap()
        .unwrap();
    assert_eq!(decoded.width(), 2);
}
