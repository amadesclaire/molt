//! Headless rendering and golden-image testing for molt.
//!
//! - [`GpuContext`] renders a [`vello::Scene`] offscreen with wgpu and reads
//!   the pixels back as RGBA8. It falls back to a software adapter such as
//!   Mesa's lavapipe, so it runs on machines without a GPU.
//! - [`render_scene_to_rgba`] does the same with one shared context per
//!   process, for tests.
//! - [`assert_golden!`] and [`check_golden`] compare pixels against PNG
//!   goldens. Run with `UPDATE_GOLDENS=1` to rewrite them. On a mismatch,
//!   `{name}.actual.png` and `{name}.diff.png` are written beside the golden.
//!
//! Goldens are generated on lavapipe, so CI should render with lavapipe too.

mod error;
mod golden;
mod gpu;
mod png_io;

pub use error::HarnessError;
pub use golden::{
    Comparison, DIFF_MISMATCH_COLOR, GoldenFailure, GoldenOptions, UPDATE_GOLDENS_ENV, assert_matches_golden,
    assert_matches_golden_in, assert_matches_golden_in_with_options, check_golden, compare_rgba,
};
pub use gpu::{GpuContext, render_scene_to_rgba};
pub use png_io::{read_png, write_png};

/// Re-exported so callers can build scenes and colors without naming
/// vello as a direct dependency.
pub use vello;
