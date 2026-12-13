//! Fonts bundled for tests and goldens.
//!
//! Noto Sans Regular and Bold, unhinted static TrueType files from the Noto
//! project, licensed under the SIL Open Font License 1.1. The license text is
//! in `crates/molt_text/assets/fonts/OFL.txt`. Only compiled with the
//! `test-fonts` feature.

/// Noto Sans Regular (weight 400).
pub static REGULAR: &[u8] = include_bytes!("../assets/fonts/NotoSans-Regular.ttf");

/// Noto Sans Bold (weight 700).
pub static BOLD: &[u8] = include_bytes!("../assets/fonts/NotoSans-Bold.ttf");

/// The family name both fonts register under.
pub const FAMILY: &str = "Noto Sans";
