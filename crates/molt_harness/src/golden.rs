//! Comparing rendered pixels against golden PNG files.

use std::fmt;
use std::path::{Path, PathBuf};

use crate::HarnessError;
use crate::png_io::{check_len, read_png, write_png};

/// The environment variable that switches golden checks to rewriting goldens.
pub const UPDATE_GOLDENS_ENV: &str = "UPDATE_GOLDENS";

/// The color of mismatched pixels in a diff image: opaque magenta.
pub const DIFF_MISMATCH_COLOR: [u8; 4] = [255, 0, 255, 255];

/// How strict a golden comparison is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GoldenOptions {
    /// Largest per-channel difference (0 to 255) that still counts as a match.
    pub channel_tolerance: u8,
    /// How many pixels may differ by more than the tolerance before the
    /// comparison fails.
    pub max_mismatched_pixels: usize,
}

impl Default for GoldenOptions {
    /// A tolerance of 2 per channel and no mismatched pixels.
    fn default() -> Self {
        Self {
            channel_tolerance: 2,
            max_mismatched_pixels: 0,
        }
    }
}

/// The result of [`compare_rgba`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comparison {
    /// Pixels where some channel differs by more than the tolerance.
    pub mismatched_pixels: usize,
    /// Largest per-channel difference over the whole image, mismatched or not.
    pub max_channel_delta: u8,
    /// RGBA8 diff image: mismatched pixels in [`DIFF_MISMATCH_COLOR`] over a
    /// dimmed grayscale copy of the expected image.
    pub diff_rgba: Vec<u8>,
}

impl Comparison {
    /// Whether the mismatch count is within `options.max_mismatched_pixels`.
    pub fn passes(&self, options: &GoldenOptions) -> bool {
        self.mismatched_pixels <= options.max_mismatched_pixels
    }
}

/// Compares two tightly packed RGBA8 images of the same size.
///
/// A pixel mismatches when any of its four channels differs by more than
/// `options.channel_tolerance`. `options.max_mismatched_pixels` is not used
/// here; see [`Comparison::passes`].
///
/// # Panics
///
/// If `actual` or `expected` is not `width * height * 4` bytes.
pub fn compare_rgba(
    actual: &[u8],
    expected: &[u8],
    width: u32,
    height: u32,
    options: &GoldenOptions,
) -> Comparison {
    let len = width as usize * height as usize * 4;
    assert_eq!(actual.len(), len, "actual image is not width * height * 4 bytes");
    assert_eq!(
        expected.len(),
        len,
        "expected image is not width * height * 4 bytes"
    );

    let mut mismatched_pixels = 0;
    let mut max_channel_delta = 0;
    let mut diff_rgba = Vec::with_capacity(len);
    for (a, e) in actual.as_chunks::<4>().0.iter().zip(expected.as_chunks::<4>().0) {
        let delta = a.iter().zip(e).map(|(&x, &y)| x.abs_diff(y)).max().unwrap_or(0);
        max_channel_delta = max_channel_delta.max(delta);
        if delta > options.channel_tolerance {
            mismatched_pixels += 1;
            diff_rgba.extend_from_slice(&DIFF_MISMATCH_COLOR);
        } else {
            let gray = dimmed_gray(*e);
            diff_rgba.extend_from_slice(&[gray, gray, gray, 255]);
        }
    }
    Comparison {
        mismatched_pixels,
        max_channel_delta,
        diff_rgba,
    }
}

/// Rec. 601 luma of a straight-alpha RGBA pixel composited over white,
/// scaled to a third so magenta stands out.
fn dimmed_gray(pixel: [u8; 4]) -> u8 {
    let alpha = u32::from(pixel[3]);
    let over_white = |c: u8| (u32::from(c) * alpha + 255 * (255 - alpha)) / 255;
    let luma = (299 * over_white(pixel[0]) + 587 * over_white(pixel[1]) + 114 * over_white(pixel[2])) / 1000;
    // luma <= 255, so luma / 3 <= 85 always fits.
    u8::try_from(luma / 3).unwrap_or(u8::MAX)
}

/// Why a golden check failed.
#[derive(Debug)]
pub enum GoldenFailure {
    /// There is no golden file yet.
    Missing {
        /// Where the golden was expected.
        golden: PathBuf,
    },
    /// The golden has different dimensions from the rendered image.
    SizeMismatch {
        /// The golden file.
        golden: PathBuf,
        /// Golden size as `(width, height)`.
        expected: (u32, u32),
        /// Rendered size as `(width, height)`.
        actual: (u32, u32),
    },
    /// Too many pixels differ.
    Mismatch {
        /// The golden file.
        golden: PathBuf,
        /// Where the rendered image was written.
        actual: PathBuf,
        /// Where the diff image was written.
        diff: PathBuf,
        /// Pixels over the channel tolerance.
        mismatched_pixels: usize,
        /// Largest per-channel difference.
        max_channel_delta: u8,
        /// The options the comparison used.
        options: GoldenOptions,
    },
    /// Reading or writing a file failed, or the input buffer had the wrong size.
    Harness(HarnessError),
}

impl fmt::Display for GoldenFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing { golden } => write!(
                f,
                "golden {} does not exist. Run with {UPDATE_GOLDENS_ENV}=1 to create it, \
                 for example `{UPDATE_GOLDENS_ENV}=1 cargo test`",
                golden.display()
            ),
            Self::SizeMismatch {
                golden,
                expected,
                actual,
            } => write!(
                f,
                "golden {} is {}x{} but the rendered image is {}x{}. \
                 Run with {UPDATE_GOLDENS_ENV}=1 if the change is intended",
                golden.display(),
                expected.0,
                expected.1,
                actual.0,
                actual.1
            ),
            Self::Mismatch {
                golden,
                actual,
                diff,
                mismatched_pixels,
                max_channel_delta,
                options,
            } => write!(
                f,
                "golden {} does not match: {mismatched_pixels} pixels differ by more than \
                 {} per channel (allowed: {}), max channel delta {max_channel_delta}.\n  \
                 actual: {}\n  diff:   {}\n\
                 Run with {UPDATE_GOLDENS_ENV}=1 if the change is intended",
                golden.display(),
                options.channel_tolerance,
                options.max_mismatched_pixels,
                actual.display(),
                diff.display()
            ),
            Self::Harness(e) => write!(f, "golden check failed: {e}"),
        }
    }
}

impl std::error::Error for GoldenFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Harness(e) => Some(e),
            Self::Missing { .. } | Self::SizeMismatch { .. } | Self::Mismatch { .. } => None,
        }
    }
}

impl From<HarnessError> for GoldenFailure {
    fn from(e: HarnessError) -> Self {
        Self::Harness(e)
    }
}

/// The golden, actual and diff file paths for a golden name.
struct GoldenPaths {
    golden: PathBuf,
    actual: PathBuf,
    diff: PathBuf,
}

impl GoldenPaths {
    fn new(dir: &Path, name: &str) -> Self {
        Self {
            golden: dir.join(format!("{name}.png")),
            actual: dir.join(format!("{name}.actual.png")),
            diff: dir.join(format!("{name}.diff.png")),
        }
    }

    /// Deletes leftover actual and diff images from an earlier failure.
    fn remove_stale(&self) -> Result<(), HarnessError> {
        for path in [&self.actual, &self.diff] {
            match std::fs::remove_file(path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(source) => {
                    return Err(HarnessError::Io {
                        path: path.clone(),
                        source,
                    });
                }
            }
        }
        Ok(())
    }
}

/// Whether `UPDATE_GOLDENS` is set to `1` (or `true`).
fn update_requested() -> bool {
    std::env::var(UPDATE_GOLDENS_ENV).is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}

/// Checks `actual_rgba` against the golden `{dir}/{name}.png`.
///
/// `name` may contain `/` to group goldens in subfolders.
///
/// With `UPDATE_GOLDENS=1` in the environment, writes the golden (creating
/// directories as needed) and succeeds. Otherwise compares against the
/// golden. On a pixel mismatch, writes `{name}.actual.png` and
/// `{name}.diff.png` beside it. On success, deletes those files if an earlier
/// run left them behind.
///
/// # Errors
///
/// A [`GoldenFailure`] describing a missing golden, a size mismatch, a pixel
/// mismatch, or an I/O problem.
pub fn check_golden(
    dir: &Path,
    name: &str,
    actual_rgba: &[u8],
    width: u32,
    height: u32,
    options: &GoldenOptions,
) -> Result<(), GoldenFailure> {
    check_golden_impl(dir, name, actual_rgba, width, height, options, update_requested())
}

/// [`check_golden`] with the update switch passed in, so tests need not touch
/// the process environment.
pub(crate) fn check_golden_impl(
    dir: &Path,
    name: &str,
    actual_rgba: &[u8],
    width: u32,
    height: u32,
    options: &GoldenOptions,
    update: bool,
) -> Result<(), GoldenFailure> {
    check_len(actual_rgba, width, height)?;
    let paths = GoldenPaths::new(dir, name);

    if update {
        if let Some(parent) = paths.golden.parent() {
            std::fs::create_dir_all(parent).map_err(|source| HarnessError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        write_png(&paths.golden, actual_rgba, width, height)?;
        paths.remove_stale()?;
        return Ok(());
    }

    if !paths.golden.exists() {
        return Err(GoldenFailure::Missing { golden: paths.golden });
    }
    let (expected, golden_width, golden_height) = read_png(&paths.golden)?;
    if (golden_width, golden_height) != (width, height) {
        return Err(GoldenFailure::SizeMismatch {
            golden: paths.golden,
            expected: (golden_width, golden_height),
            actual: (width, height),
        });
    }

    let comparison = compare_rgba(actual_rgba, &expected, width, height, options);
    if comparison.passes(options) {
        paths.remove_stale()?;
        return Ok(());
    }
    write_png(&paths.actual, actual_rgba, width, height)?;
    write_png(&paths.diff, &comparison.diff_rgba, width, height)?;
    Err(GoldenFailure::Mismatch {
        golden: paths.golden,
        actual: paths.actual,
        diff: paths.diff,
        mismatched_pixels: comparison.mismatched_pixels,
        max_channel_delta: comparison.max_channel_delta,
        options: *options,
    })
}

/// Asserts that `actual_rgba` matches the golden `{dir}/{name}.png` with
/// default [`GoldenOptions`]. See [`check_golden`].
///
/// # Panics
///
/// With the failure message if the check fails.
#[track_caller]
pub fn assert_matches_golden_in(
    dir: impl AsRef<Path>,
    name: &str,
    actual_rgba: &[u8],
    width: u32,
    height: u32,
) {
    assert_matches_golden_in_with_options(dir, name, actual_rgba, width, height, &GoldenOptions::default());
}

/// Asserts that `actual_rgba` matches the golden `{dir}/{name}.png` with the
/// given options. See [`check_golden`].
///
/// # Panics
///
/// With the failure message if the check fails.
#[track_caller]
pub fn assert_matches_golden_in_with_options(
    dir: impl AsRef<Path>,
    name: &str,
    actual_rgba: &[u8],
    width: u32,
    height: u32,
    options: &GoldenOptions,
) {
    if let Err(failure) = check_golden(dir.as_ref(), name, actual_rgba, width, height, options) {
        panic!("{failure}");
    }
}

/// Asserts that `actual_rgba` matches `tests/goldens/{name}.png` under the
/// directory in the `CARGO_MANIFEST_DIR` environment variable, which cargo
/// sets when it runs tests. Uses default [`GoldenOptions`].
///
/// Prefer the [`assert_golden!`](crate::assert_golden) macro, which resolves
/// the directory at compile time.
///
/// # Panics
///
/// If `CARGO_MANIFEST_DIR` is not set, or with the failure message if the
/// check fails.
#[track_caller]
pub fn assert_matches_golden(name: &str, actual_rgba: &[u8], width: u32, height: u32) {
    let Some(manifest_dir) = std::env::var_os("CARGO_MANIFEST_DIR") else {
        panic!(
            "assert_matches_golden: CARGO_MANIFEST_DIR is not set. \
             Run under `cargo test`, or use assert_matches_golden_in"
        );
    };
    let dir = Path::new(&manifest_dir).join("tests").join("goldens");
    assert_matches_golden_in(dir, name, actual_rgba, width, height);
}

/// Asserts that an RGBA8 image matches a golden PNG in the calling crate's
/// `tests/goldens` directory.
///
/// `assert_golden!(name, rgba, width, height)` uses default
/// [`GoldenOptions`](crate::GoldenOptions). A fifth argument passes explicit
/// options. `name` may contain `/` for subfolders. Set `UPDATE_GOLDENS=1` to
/// write the goldens instead of checking them.
///
/// ```no_run
/// # let rgba = vec![255u8; 4 * 4 * 4];
/// molt_harness::assert_golden!("widgets/button", rgba, 4, 4);
/// molt_harness::assert_golden!(
///     "widgets/button_hover",
///     rgba,
///     4,
///     4,
///     molt_harness::GoldenOptions { channel_tolerance: 4, max_mismatched_pixels: 10 }
/// );
/// ```
///
/// # Panics
///
/// With the failure message if the check fails.
#[macro_export]
macro_rules! assert_golden {
    ($name:expr, $rgba:expr, $width:expr, $height:expr $(,)?) => {
        $crate::assert_golden!($name, $rgba, $width, $height, $crate::GoldenOptions::default())
    };
    ($name:expr, $rgba:expr, $width:expr, $height:expr, $options:expr $(,)?) => {
        $crate::assert_matches_golden_in_with_options(
            ::std::path::Path::new(::core::concat!(
                ::core::env!("CARGO_MANIFEST_DIR"),
                "/tests/goldens"
            )),
            $name,
            ::core::convert::AsRef::<[u8]>::as_ref(&$rgba),
            $width,
            $height,
            &$options,
        )
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A fresh directory under the system temp dir, removed on drop.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            static COUNTER: AtomicUsize = AtomicUsize::new(0);
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!("molt_harness_{tag}_{}_{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn solid(width: u32, height: u32, px: [u8; 4]) -> Vec<u8> {
        px.repeat(width as usize * height as usize)
    }

    const OPTS: GoldenOptions = GoldenOptions {
        channel_tolerance: 2,
        max_mismatched_pixels: 0,
    };

    #[test]
    fn default_options() {
        assert_eq!(GoldenOptions::default(), OPTS);
    }

    #[test]
    fn identical_images_match() {
        let img = solid(3, 2, [10, 20, 30, 255]);
        let c = compare_rgba(&img, &img, 3, 2, &OPTS);
        assert_eq!(c.mismatched_pixels, 0);
        assert_eq!(c.max_channel_delta, 0);
        assert!(c.passes(&OPTS));
        assert_eq!(c.diff_rgba.len(), img.len());
    }

    #[test]
    fn within_tolerance_matches() {
        let a = solid(2, 2, [100, 100, 100, 255]);
        let b = solid(2, 2, [102, 98, 101, 253]);
        let c = compare_rgba(&a, &b, 2, 2, &OPTS);
        assert_eq!(c.mismatched_pixels, 0);
        assert_eq!(c.max_channel_delta, 2);
        assert!(c.passes(&OPTS));
    }

    #[test]
    fn over_tolerance_mismatches() {
        let a = solid(2, 2, [100, 100, 100, 255]);
        let mut b = a.clone();
        b[4 + 1] = 103; // pixel 1, green, delta 3
        let c = compare_rgba(&a, &b, 2, 2, &OPTS);
        assert_eq!(c.mismatched_pixels, 1);
        assert_eq!(c.max_channel_delta, 3);
        assert!(!c.passes(&OPTS));
    }

    #[test]
    fn mismatch_budget() {
        let a = solid(4, 1, [0, 0, 0, 255]);
        let mut b = a.clone();
        b[0] = 200;
        b[4] = 200;
        let c = compare_rgba(&a, &b, 4, 1, &OPTS);
        assert_eq!(c.mismatched_pixels, 2);
        let two = GoldenOptions {
            max_mismatched_pixels: 2,
            ..OPTS
        };
        let one = GoldenOptions {
            max_mismatched_pixels: 1,
            ..OPTS
        };
        assert!(c.passes(&two));
        assert!(!c.passes(&one));
    }

    #[test]
    fn diff_image_colors() {
        let expected = vec![
            255, 255, 255, 255, // white
            0, 0, 0, 255, // black
            255, 0, 0, 255, // red, will mismatch
        ];
        let mut actual = expected.clone();
        actual[9] = 255; // red -> yellow
        let c = compare_rgba(&actual, &expected, 3, 1, &OPTS);
        assert_eq!(c.mismatched_pixels, 1);
        assert_eq!(&c.diff_rgba[0..4], &[85, 85, 85, 255]);
        assert_eq!(&c.diff_rgba[4..8], &[0, 0, 0, 255]);
        assert_eq!(&c.diff_rgba[8..12], &DIFF_MISMATCH_COLOR);
    }

    #[test]
    fn diff_gray_composites_transparent_over_white() {
        let expected = vec![0, 0, 0, 0];
        let c = compare_rgba(&expected, &expected, 1, 1, &OPTS);
        assert_eq!(c.diff_rgba, vec![85, 85, 85, 255]);
    }

    #[test]
    #[should_panic(expected = "actual image")]
    fn compare_rejects_wrong_length() {
        let _ = compare_rgba(&[0; 4], &[0; 8], 2, 1, &OPTS);
    }

    #[test]
    fn missing_golden_suggests_update() {
        let tmp = TempDir::new("missing");
        let img = solid(2, 2, [1, 2, 3, 255]);
        let err = check_golden_impl(&tmp.0, "nope", &img, 2, 2, &OPTS, false).unwrap_err();
        assert!(matches!(err, GoldenFailure::Missing { .. }));
        assert!(err.to_string().contains("UPDATE_GOLDENS=1"));
    }

    #[test]
    fn update_writes_golden_in_subfolder_then_passes() {
        let tmp = TempDir::new("update");
        let img = solid(3, 2, [9, 8, 7, 255]);
        check_golden_impl(&tmp.0, "group/sub/thing", &img, 3, 2, &OPTS, true).unwrap();
        let golden = tmp.0.join("group/sub/thing.png");
        assert!(golden.is_file());
        assert_eq!(read_png(&golden).unwrap(), (img.clone(), 3, 2));
        check_golden_impl(&tmp.0, "group/sub/thing", &img, 3, 2, &OPTS, false).unwrap();
    }

    #[test]
    fn size_mismatch_fails() {
        let tmp = TempDir::new("size");
        let img = solid(2, 2, [0, 0, 0, 255]);
        check_golden_impl(&tmp.0, "s", &img, 2, 2, &OPTS, true).unwrap();
        let wide = solid(4, 1, [0, 0, 0, 255]);
        let err = check_golden_impl(&tmp.0, "s", &wide, 4, 1, &OPTS, false).unwrap_err();
        assert!(matches!(
            err,
            GoldenFailure::SizeMismatch {
                expected: (2, 2),
                actual: (4, 1),
                ..
            }
        ));
    }

    #[test]
    fn mismatch_writes_artifacts_and_success_cleans_them() {
        let tmp = TempDir::new("mismatch");
        let good = solid(2, 2, [0, 0, 255, 255]);
        check_golden_impl(&tmp.0, "m", &good, 2, 2, &OPTS, true).unwrap();

        let mut bad = good.clone();
        bad[0] = 255;
        let err = check_golden_impl(&tmp.0, "m", &bad, 2, 2, &OPTS, false).unwrap_err();
        let actual_path = tmp.0.join("m.actual.png");
        let diff_path = tmp.0.join("m.diff.png");
        match &err {
            GoldenFailure::Mismatch {
                actual,
                diff,
                mismatched_pixels,
                max_channel_delta,
                ..
            } => {
                assert_eq!(actual, &actual_path);
                assert_eq!(diff, &diff_path);
                assert_eq!(*mismatched_pixels, 1);
                assert_eq!(*max_channel_delta, 255);
            }
            other => panic!("expected Mismatch, got {other:?}"),
        }
        let message = err.to_string();
        assert!(message.contains("1 pixels differ"), "{message}");
        assert!(message.contains("m.diff.png"), "{message}");
        assert_eq!(read_png(&actual_path).unwrap().0, bad);
        let (diff, _, _) = read_png(&diff_path).unwrap();
        assert_eq!(&diff[0..4], &DIFF_MISMATCH_COLOR);

        // Within budget: passes and removes the stale artifacts.
        let lenient = GoldenOptions {
            max_mismatched_pixels: 1,
            ..OPTS
        };
        check_golden_impl(&tmp.0, "m", &bad, 2, 2, &lenient, false).unwrap();
        assert!(!actual_path.exists());
        assert!(!diff_path.exists());
    }

    #[test]
    fn wrong_buffer_length_is_an_error() {
        let tmp = TempDir::new("len");
        let err = check_golden_impl(&tmp.0, "x", &[0; 7], 2, 1, &OPTS, true).unwrap_err();
        assert!(matches!(
            err,
            GoldenFailure::Harness(HarnessError::BufferSize {
                expected: 8,
                actual: 7
            })
        ));
    }

    #[test]
    fn assert_in_panics_with_message() {
        if update_requested() {
            // The public helper honors UPDATE_GOLDENS, so it would not panic.
            return;
        }
        let tmp = TempDir::new("assert");
        let img = solid(1, 1, [0, 0, 0, 255]);
        let dir = tmp.0.clone();
        let result = std::panic::catch_unwind(move || {
            assert_matches_golden_in(&dir, "absent", &img, 1, 1);
        });
        let payload = result.unwrap_err();
        let message = payload.downcast_ref::<String>().unwrap();
        assert!(message.contains("UPDATE_GOLDENS=1"), "{message}");
    }
}
