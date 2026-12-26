//! Foundation types for molt, a Rust port of Flutter's UI architecture.
//!
//! This crate has no rendering dependencies. It holds:
//!
//! - geometry: [`Offset`], [`Size`], [`Rect`], [`Radius`], [`RRect`], [`EdgeInsets`]
//! - corners and directional insets: [`BorderRadius`], [`EdgeInsetsDirectional`]
//! - placement: [`Alignment`], [`AlignmentDirectional`], [`TextDirection`],
//!   [`BoxFit`] with [`apply_box_fit`]
//! - flex, stack and clip settings: [`MainAxisAlignment`], [`MainAxisSize`],
//!   [`CrossAxisAlignment`], [`VerticalDirection`], [`FlexFit`], [`StackFit`], [`Clip`]
//! - layout input: [`BoxConstraints`]
//! - scrolling directions: [`AxisDirection`], [`GrowthDirection`], [`ScrollDirection`]
//! - [`Color`]
//! - [`Affine`], a 2D affine transform
//! - [`tree::Tree`], an arena-backed tree whose links are typed `slotmap` keys.
//!   Every tree in molt (render, element, focus) is built on it.
//!
//! All coordinates are `f64` logical pixels, matching Flutter's `double`.

mod affine;
mod alignment;
mod border_radius;
mod box_fit;
mod color;
mod constraints;
mod edge_insets_directional;
mod geometry;
mod layout_enums;
mod scroll;
pub mod tree;

pub use affine::Affine;
pub use alignment::{Alignment, AlignmentDirectional, TextDirection};
pub use border_radius::BorderRadius;
pub use box_fit::{BoxFit, FittedSizes, apply_box_fit};
pub use color::Color;
pub use constraints::BoxConstraints;
pub use edge_insets_directional::EdgeInsetsDirectional;
pub use geometry::{Axis, EdgeInsets, Offset, RRect, Radius, Rect, Size};
pub use layout_enums::{
    Clip, CrossAxisAlignment, FlexFit, MainAxisAlignment, MainAxisSize, StackFit, VerticalDirection,
};
pub use scroll::{AxisDirection, GrowthDirection, ScrollDirection};
pub use slotmap;
