//! Backend-neutral drawing for molt.
//!
//! Render objects paint through a [`Canvas`], which records [`DrawOp`]s into
//! a [`DisplayList`]. The list is plain data (`Debug + Clone + PartialEq`), so
//! paint output can be asserted in unit tests with no GPU. A backend such as
//! `molt_vello` plays it back.
//!
//! - [`Paint`], [`PaintStyle`]: how shapes are filled or stroked
//! - [`Path`], [`PathEl`]: vector paths
//! - [`Canvas`]: the recorder, mirroring Flutter's `Canvas`
//! - [`FontBlob`], [`Glyph`], [`GlyphRun`]: positioned text, shaped elsewhere
//! - [`DisplayList`], [`DrawOp`]: the recorded commands

mod canvas;
mod display_list;
mod paint;
mod path;
mod text;

pub use canvas::Canvas;
pub use display_list::{DisplayList, DrawOp};
pub use paint::{Paint, PaintStyle};
pub use path::{Path, PathEl};
pub use text::{FontBlob, Glyph, GlyphRun};
