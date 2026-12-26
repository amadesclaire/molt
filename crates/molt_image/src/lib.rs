//! Image decoding, resizing and caching for molt.
//!
//! - [`decode`] turns PNG, JPEG, GIF, WebP and BMP bytes into a
//!   [`DecodedImage`]: one or more [`Frame`]s of straight-alpha RGBA8
//!   [`molt_paint::Image`]s, with frame delays, a [`LoopCount`] and the
//!   detected [`ImageFormat`]. EXIF orientation is applied.
//! - [`decode_resized`] decodes and then scales down, Flutter's
//!   `cacheWidth` / `cacheHeight`. [`resize`] is the resampler: an exact
//!   area average in linear light.
//! - [`peek_size`] reads the size from the headers only.
//! - [`ImageCache`] keeps decoded images, least recently used first out,
//!   within Flutter's default limits of 1000 entries and 100 MiB.
//! - [`ImageSource`] names bytes in memory or a file and loads them
//!   synchronously.
//!
//! Decoding is pure Rust (the `image` crate's PNG, `zune-jpeg`, `gif` and
//! `image-webp` decoders). Malformed or truncated data returns an
//! [`ImageError`]; it never panics.
//!
//! Everything here is synchronous. The widget layer will decode on the
//! calling thread or hand the work to a worker thread; [`DecodedImage`] is
//! `Send + Sync` for that.

mod cache;
mod decode;
mod error;
mod resize;
mod source;

pub use cache::{ByteSize, DEFAULT_MAX_BYTES, DEFAULT_MAX_ENTRIES, ImageCache};
pub use decode::{
    DecodedImage, Frame, ImageFormat, LoopCount, MAX_DECODED_BYTES, decode, decode_resized, peek_size,
};
pub use error::ImageError;
pub use resize::resize;
pub use source::ImageSource;
