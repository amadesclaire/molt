//! Backend-neutral drawing for molt.
//!
//! Render objects paint through a [`Canvas`], which records [`DrawOp`]s into
//! a [`DisplayList`]. The list is plain data (`Debug + Clone + PartialEq`), so
//! paint output can be asserted in unit tests with no GPU. A backend such as
//! `molt_vello` plays it back.
//!
//! - [`Paint`], [`PaintStyle`], [`StrokeCap`], [`StrokeJoin`], [`BlendMode`],
//!   [`FilterQuality`]: how shapes are filled or stroked
//! - [`Shader`], [`Gradient`], [`GradientSpec`], [`ColorStop`], [`TileMode`]:
//!   gradients, in local coordinates or relative to a box
//! - [`Image`]: decoded RGBA8 pixels
//! - [`paint_image`], [`ImagePaintOptions`], [`ImageRepeat`], [`ColorFilter`],
//!   [`DecorationImage`]: Flutter's `paintImage`, fitting, tiling and
//!   nine-patch drawing of images into boxes
//! - [`shadow_layers`], [`ShadowLayer`]: the model behind `draw_shadow`
//! - [`PaintError`]: why a paint value could not be built
//! - [`Path`], [`PathEl`], [`PathFillType`]: vector paths, with hit testing
//!   ([`Path::contains`]) and light measuring ([`Path::length`])
//! - [`Canvas`]: the recorder, mirroring Flutter's `Canvas`
//! - [`BoxDecoration`], [`Border`], [`BorderSide`], [`BorderStyle`],
//!   [`BoxShadow`], [`BoxShape`]: Flutter's box decoration, painted through a [`Canvas`]
//! - [`FontBlob`], [`Glyph`], [`GlyphRun`]: positioned text, shaped elsewhere
//! - [`DisplayList`], [`DrawOp`]: the recorded commands

mod canvas;
mod decoration;
mod display_list;
mod error;
mod gradient;
mod image;
mod image_painting;
mod paint;
mod path;
mod shadow;
mod text;

pub use canvas::Canvas;
pub use decoration::{Border, BorderSide, BorderStyle, BoxDecoration, BoxShadow, BoxShape};
pub use display_list::{DisplayList, DrawOp};
pub use error::PaintError;
pub use gradient::{ColorStop, Gradient, GradientSpec, Shader, TileMode};
pub use image::Image;
pub use image_painting::{
    ColorFilter, DecorationImage, ImagePaintOptions, ImageRepeat, image_tile_rects, nine_patch_rects,
    paint_image,
};
pub use paint::{BlendMode, FilterQuality, Paint, PaintStyle, StrokeCap, StrokeJoin};
pub use path::{FLATTEN_TOLERANCE, Path, PathEl, PathFillType};
pub use shadow::{AMBIENT_ALPHA, SPOT_ALPHA, ShadowLayer, shadow_layers};
pub use text::{FontBlob, Glyph, GlyphRun};
