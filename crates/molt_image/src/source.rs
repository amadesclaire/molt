//! [`ImageSource`]: where encoded image bytes come from.

use std::path::PathBuf;
use std::sync::Arc;

use crate::{DecodedImage, ImageError, decode, decode_resized};

/// Where an image's encoded bytes come from. Flutter's `MemoryImage` and
/// `FileImage`; there is no network source.
///
/// Usable as an [`ImageCache`](crate::ImageCache) key: two sources are equal
/// when they hold the same bytes or name the same path. Hashing a
/// [`Memory`](Self::Memory) source hashes its bytes.
///
/// Loading is synchronous. Async loading is out of scope here: the widget
/// layer will call [`load`](Self::load) directly or on a worker thread
/// (a [`DecodedImage`] is `Send + Sync`) and deliver the result.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ImageSource {
    /// Encoded bytes already in memory.
    Memory(Arc<[u8]>),
    /// An encoded image file.
    File(PathBuf),
}

impl ImageSource {
    /// The encoded bytes, reading the file for [`File`](Self::File).
    ///
    /// # Errors
    ///
    /// [`ImageError::Io`] when the file cannot be read.
    pub fn bytes(&self) -> Result<Arc<[u8]>, ImageError> {
        match self {
            Self::Memory(bytes) => Ok(Arc::clone(bytes)),
            Self::File(path) => std::fs::read(path).map(Arc::from).map_err(|e| ImageError::Io {
                path: path.clone(),
                kind: e.kind(),
                message: e.to_string(),
            }),
        }
    }

    /// Reads and decodes the image. See [`decode`].
    ///
    /// # Errors
    ///
    /// As for [`bytes`](Self::bytes) and [`decode`].
    pub fn load(&self) -> Result<DecodedImage, ImageError> {
        decode(&self.bytes()?)
    }

    /// Reads and decodes the image, scaled down to the target size. See
    /// [`decode_resized`].
    ///
    /// # Errors
    ///
    /// As for [`bytes`](Self::bytes) and [`decode_resized`].
    pub fn load_resized(
        &self,
        target_width: Option<u32>,
        target_height: Option<u32>,
    ) -> Result<DecodedImage, ImageError> {
        decode_resized(&self.bytes()?, target_width, target_height)
    }
}

impl From<Vec<u8>> for ImageSource {
    fn from(bytes: Vec<u8>) -> Self {
        Self::Memory(bytes.into())
    }
}

impl From<&[u8]> for ImageSource {
    fn from(bytes: &[u8]) -> Self {
        Self::Memory(bytes.into())
    }
}

impl From<PathBuf> for ImageSource {
    fn from(path: PathBuf) -> Self {
        Self::File(path)
    }
}
