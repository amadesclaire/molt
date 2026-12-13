//! Foundation types for molt, a Rust port of Flutter's UI architecture.
//!
//! This crate has no rendering dependencies. It holds:
//!
//! - geometry: [`Offset`], [`Size`], [`Rect`], [`Radius`], [`RRect`], [`EdgeInsets`]
//! - layout input: [`BoxConstraints`]
//! - [`Color`]
//! - [`Affine`], a 2D affine transform
//! - [`tree::Tree`], an arena-backed tree whose links are typed `slotmap` keys.
//!   Every tree in molt (render, element, layer) is built on it.
//!
//! All coordinates are `f64` logical pixels, matching Flutter's `double`.

mod affine;
mod color;
mod constraints;
mod geometry;
pub mod tree;

pub use affine::Affine;
pub use color::Color;
pub use constraints::BoxConstraints;
pub use geometry::{Axis, EdgeInsets, Offset, RRect, Radius, Rect, Size};
pub use slotmap;
