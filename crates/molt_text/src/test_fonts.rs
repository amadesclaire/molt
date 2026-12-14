//! Fonts bundled for tests and goldens.
//!
//! Noto Sans Regular and Bold, unhinted static TrueType files from the Noto
//! project, licensed under the SIL Open Font License 1.1. The license text is
//! in `crates/molt_text/assets/fonts/OFL.txt`. Noto Sans Hebrew, see
//! [`HEBREW`], has its own copy of the license. Only compiled with the
//! `test-fonts` feature.

/// Noto Sans Regular (weight 400).
pub static REGULAR: &[u8] = include_bytes!("../assets/fonts/NotoSans-Regular.ttf");

/// Noto Sans Bold (weight 700).
pub static BOLD: &[u8] = include_bytes!("../assets/fonts/NotoSans-Bold.ttf");

/// The family name both fonts register under.
pub const FAMILY: &str = "Noto Sans";

/// Noto Sans Hebrew Regular (weight 400), an unhinted static TrueType file
/// from the Noto project, licensed under the SIL Open Font License 1.1
/// (`crates/molt_text/assets/fonts/OFL-NotoSansHebrew.txt`). Not part of
/// [`FontCollection::with_test_fonts`](crate::FontCollection::with_test_fonts):
/// register it where a test needs right-to-left text, with
/// [`HEBREW_FAMILY`] as a fallback family.
pub static HEBREW: &[u8] = include_bytes!("../assets/fonts/NotoSansHebrew-Regular.ttf");

/// The family name [`HEBREW`] registers under.
pub const HEBREW_FAMILY: &str = "Noto Sans Hebrew";
