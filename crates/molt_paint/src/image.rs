//! Decoded raster images.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use molt_core::{Rect, Size};

use crate::PaintError;

static NEXT_IMAGE_ID: AtomicU64 = AtomicU64::new(1);

/// A decoded image: RGBA8 pixels with straight (not premultiplied) alpha,
/// row by row from the top-left corner.
///
/// Mirrors Flutter's `ui.Image`. Each image gets a process-unique
/// [`id`](Self::id) when it is created. Clones share the id and the pixels,
/// so backends can key texture caches on it, and two images are equal when
/// their ids are.
#[derive(Clone)]
pub struct Image {
    id: u64,
    width: u32,
    height: u32,
    data: Arc<[u8]>,
}

impl Image {
    /// Wraps `width * height` RGBA8 pixels with straight alpha.
    ///
    /// # Errors
    ///
    /// [`PaintError::ImageDataLength`] when `data` is not exactly
    /// `width * height * 4` bytes long.
    pub fn new(width: u32, height: u32, data: impl Into<Arc<[u8]>>) -> Result<Self, PaintError> {
        let data = data.into();
        let expected = usize::try_from(width)
            .ok()
            .zip(usize::try_from(height).ok())
            .and_then(|(w, h)| w.checked_mul(h)?.checked_mul(4));
        if expected != Some(data.len()) {
            return Err(PaintError::ImageDataLength {
                expected,
                actual: data.len(),
            });
        }
        Ok(Self {
            id: NEXT_IMAGE_ID.fetch_add(1, Ordering::Relaxed),
            width,
            height,
            data,
        })
    }

    /// Process-unique identity, shared by clones.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Width in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Height in pixels.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// The pixels: RGBA8, straight alpha, rows top to bottom.
    pub fn data(&self) -> &Arc<[u8]> {
        &self.data
    }

    /// The size in pixels, as logical pixels at a scale of one.
    pub fn size(&self) -> Size {
        Size::new(f64::from(self.width), f64::from(self.height))
    }

    /// The rectangle covering the whole image, at the origin.
    pub fn bounds(&self) -> Rect {
        Rect::from_ltwh(0.0, 0.0, f64::from(self.width), f64::from(self.height))
    }
}

impl PartialEq for Image {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl fmt::Debug for Image {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Image")
            .field("id", &self.id)
            .field("width", &self.width)
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_checks_length_and_assigns_ids() {
        let a = Image::new(2, 1, vec![0u8; 8]).unwrap();
        let b = Image::new(2, 1, vec![0u8; 8]).unwrap();
        assert_ne!(a.id(), b.id());
        assert_ne!(a, b);
        let c = a.clone();
        assert_eq!(a, c);
        assert_eq!(a.id(), c.id());
        assert!(Arc::ptr_eq(a.data(), c.data()));
        assert_eq!((a.width(), a.height()), (2, 1));
        assert_eq!(a.size(), Size::new(2.0, 1.0));
        assert_eq!(a.bounds(), Rect::from_ltwh(0.0, 0.0, 2.0, 1.0));
        assert_eq!(
            Image::new(2, 2, vec![0u8; 15]),
            Err(PaintError::ImageDataLength {
                expected: Some(16),
                actual: 15
            })
        );
        assert!(Image::new(0, 0, Vec::new()).is_ok());
    }

    #[test]
    fn debug_omits_pixels() {
        let a = Image::new(1, 1, vec![1u8, 2, 3, 4]).unwrap();
        let text = format!("{a:?}");
        assert!(text.starts_with("Image { id: "));
        assert!(text.contains("width: 1, height: 1"));
    }
}
