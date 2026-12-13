//! Plain-data glyph runs.
//!
//! Shaping and line breaking happen in `molt_text`. What reaches the display
//! list is already positioned glyphs, so `molt_paint` and the backends do not
//! depend on a shaping library.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use molt_core::Rect;

static NEXT_FONT_ID: AtomicU64 = AtomicU64::new(1);

/// The bytes of a font file, shared cheaply.
///
/// Each blob gets a process-unique [`id`](Self::id) when it is created. Clones
/// share the id, so backends can key font caches on it.
#[derive(Clone)]
pub struct FontBlob {
    id: u64,
    data: Arc<[u8]>,
    index: u32,
}

impl FontBlob {
    /// Wraps font file bytes. `index` selects a face inside a font collection
    /// file and is zero for ordinary single-face files.
    pub fn new(data: impl Into<Arc<[u8]>>, index: u32) -> Self {
        Self {
            id: NEXT_FONT_ID.fetch_add(1, Ordering::Relaxed),
            data: data.into(),
            index,
        }
    }

    /// Process-unique identity, shared by clones.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// The font file bytes.
    pub fn data(&self) -> &Arc<[u8]> {
        &self.data
    }

    /// The face index inside the file.
    pub fn index(&self) -> u32 {
        self.index
    }
}

impl PartialEq for FontBlob {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && self.index == other.index
    }
}

impl fmt::Debug for FontBlob {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FontBlob")
            .field("id", &self.id)
            .field("index", &self.index)
            .field("len", &self.data.len())
            .finish()
    }
}

/// One positioned glyph.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glyph {
    /// Glyph index in the font.
    pub id: u32,
    /// Horizontal position of the glyph origin, relative to the run origin.
    pub x: f32,
    /// Vertical position of the glyph origin (the baseline), relative to the run origin.
    pub y: f32,
}

/// A sequence of glyphs from one font at one size.
#[derive(Clone, Debug, PartialEq)]
pub struct GlyphRun {
    /// The font.
    pub font: FontBlob,
    /// Font size in logical pixels per em.
    pub font_size: f32,
    /// The glyphs, positioned relative to the run origin.
    pub glyphs: Arc<[Glyph]>,
    /// Variation axis settings as normalized 2.14 fixed-point coordinates. Empty for static fonts.
    pub normalized_coords: Arc<[i16]>,
    /// Horizontal skew angle in radians for synthesized italics, if any.
    pub synthetic_skew: Option<f32>,
    /// Whether to apply font hinting.
    pub hint: bool,
    /// Ink bounds of the run relative to the run origin. Used for display list bounds.
    pub bounds: Rect,
}
