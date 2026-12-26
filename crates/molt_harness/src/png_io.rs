//! Reading and writing RGBA8 PNG files.

use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;

use crate::HarnessError;

/// Checks that `rgba` holds exactly `width * height * 4` bytes.
pub(crate) fn check_len(rgba: &[u8], width: u32, height: u32) -> Result<(), HarnessError> {
    let expected = width as usize * height as usize * 4;
    if rgba.len() == expected {
        Ok(())
    } else {
        Err(HarnessError::BufferSize {
            expected,
            actual: rgba.len(),
        })
    }
}

/// Writes tightly packed RGBA8 pixels to a PNG file.
///
/// The parent directory must exist.
///
/// # Errors
///
/// [`HarnessError::BufferSize`] if `rgba` is not `width * height * 4` bytes,
/// or an I/O or encoding error.
pub fn write_png(path: impl AsRef<Path>, rgba: &[u8], width: u32, height: u32) -> Result<(), HarnessError> {
    let path = path.as_ref();
    check_len(rgba, width, height)?;
    let encode_err = |source| HarnessError::PngEncode {
        path: path.to_path_buf(),
        source,
    };
    let file = File::create(path).map_err(|source| HarnessError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(encode_err)?;
    writer.write_image_data(rgba).map_err(encode_err)?;
    writer.finish().map_err(encode_err)
}

/// Reads a PNG file as tightly packed RGBA8 pixels.
///
/// Any color type and bit depth is accepted: palettes and low bit depths are
/// expanded, 16-bit samples are truncated to 8 bits, and missing alpha is
/// filled with 255. Returns `(rgba, width, height)`.
///
/// # Errors
///
/// An I/O or decoding error.
pub fn read_png(path: impl AsRef<Path>) -> Result<(Vec<u8>, u32, u32), HarnessError> {
    let path = path.as_ref();
    let decode_err = |source| HarnessError::PngDecode {
        path: path.to_path_buf(),
        source,
    };
    let file = File::open(path).map_err(|source| HarnessError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let mut decoder = png::Decoder::new(BufReader::new(file));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(decode_err)?;
    let size = reader
        .output_buffer_size()
        .ok_or_else(|| decode_err(png::DecodingError::LimitsExceeded))?;
    let mut buf = vec![0; size];
    let info = reader.next_frame(&mut buf).map_err(decode_err)?;
    buf.truncate(info.buffer_size());
    let (width, height) = (info.width, info.height);

    let rgba = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => buf
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => buf
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        png::ColorType::Grayscale => buf.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        // `normalize_to_color8` expands palettes, so this is unreachable in
        // practice. Treat it as a decoding error rather than guessing.
        png::ColorType::Indexed => {
            return Err(HarnessError::UnsupportedPng {
                path: path.to_path_buf(),
                reason: "palette was not expanded",
            });
        }
    };
    Ok((rgba, width, height))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(tag: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("molt_harness_png_{tag}_{}.png", std::process::id()))
    }

    fn write_raw(path: &Path, color: png::ColorType, depth: png::BitDepth, data: &[u8]) {
        let file = File::create(path).unwrap();
        let mut encoder = png::Encoder::new(BufWriter::new(file), 2, 1);
        encoder.set_color(color);
        encoder.set_depth(depth);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(data).unwrap();
        writer.finish().unwrap();
    }

    #[test]
    fn round_trip() {
        let path = temp_path("round_trip");
        let rgba: Vec<u8> = (0..3 * 2 * 4).map(|i| u8::try_from(i * 7).unwrap()).collect();
        write_png(&path, &rgba, 3, 2).unwrap();
        let read = read_png(&path);
        let _ = std::fs::remove_file(&path);
        assert_eq!(read.unwrap(), (rgba, 3, 2));
    }

    #[test]
    fn write_rejects_wrong_length() {
        let path = temp_path("wrong_len");
        let err = write_png(&path, &[0; 5], 1, 1).unwrap_err();
        assert!(matches!(
            err,
            HarnessError::BufferSize {
                expected: 4,
                actual: 5
            }
        ));
        assert!(!path.exists());
    }

    #[test]
    fn read_normalizes_rgb_and_gray() {
        let path = temp_path("rgb");
        write_raw(
            &path,
            png::ColorType::Rgb,
            png::BitDepth::Eight,
            &[1, 2, 3, 4, 5, 6],
        );
        let rgb = read_png(&path);
        write_raw(&path, png::ColorType::Grayscale, png::BitDepth::Eight, &[10, 20]);
        let gray = read_png(&path);
        write_raw(
            &path,
            png::ColorType::GrayscaleAlpha,
            png::BitDepth::Eight,
            &[10, 128, 20, 0],
        );
        let gray_alpha = read_png(&path);
        write_raw(
            &path,
            png::ColorType::Rgba,
            png::BitDepth::Sixteen,
            &[
                0xAB, 0xCD, 0, 0, 0xFF, 0xFF, 0x12, 0x34, 0, 0, 0, 0, 0, 0, 0xFF, 0xFF,
            ],
        );
        let rgba16 = read_png(&path);
        let _ = std::fs::remove_file(&path);

        assert_eq!(rgb.unwrap(), (vec![1, 2, 3, 255, 4, 5, 6, 255], 2, 1));
        assert_eq!(gray.unwrap(), (vec![10, 10, 10, 255, 20, 20, 20, 255], 2, 1));
        assert_eq!(gray_alpha.unwrap(), (vec![10, 10, 10, 128, 20, 20, 20, 0], 2, 1));
        assert_eq!(rgba16.unwrap(), (vec![0xAB, 0, 0xFF, 0x12, 0, 0, 0, 0xFF], 2, 1));
    }

    #[test]
    fn read_missing_file_is_io_error() {
        let err = read_png(temp_path("does_not_exist")).unwrap_err();
        assert!(matches!(err, HarnessError::Io { .. }));
    }
}
