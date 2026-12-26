//! The font database used for shaping.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use molt_paint::FontBlob;
use parley::fontique::{Blob, Collection, CollectionOptions, GenericFamily, SourceCache};
use parley::{FontContext, FontData, LayoutContext};

static NEXT_COLLECTION_ID: AtomicU64 = AtomicU64::new(1);

/// The fonts that text is shaped with, plus shaping scratch space.
///
/// Only fonts registered with [`register_font`](Self::register_font) are
/// ever used. Fonts installed on the machine are not discovered, so layout is
/// the same everywhere.
///
/// A collection also hands out [`FontBlob`]s for the fonts it shapes with.
/// The same font data always maps to the same blob, and so to the same
/// [`FontBlob::id`], which backends use as a glyph cache key.
pub struct FontCollection {
    /// Process-unique identity, so a [`Paragraph`](crate::Paragraph) can tell
    /// which collection it was shaped with.
    id: u64,
    /// Bumped whenever registered fonts or the default family change, so
    /// paragraphs know to shape again.
    generation: u64,
    pub(crate) font_cx: FontContext,
    /// The brush is an index into a paragraph's style table.
    pub(crate) layout_cx: LayoutContext<u32>,
    /// Registered font bytes by parley blob id.
    sources: HashMap<u64, Arc<[u8]>>,
    /// Blobs handed out so far, by parley blob id and face index.
    blobs: HashMap<(u64, u32), FontBlob>,
    default_family: Option<String>,
    /// Families tried, in order, after a style's own families and the
    /// default family.
    fallback_families: Vec<String>,
}

impl FontCollection {
    /// An empty collection with no fonts at all.
    ///
    /// Text laid out before any font is registered has line metrics but no
    /// glyphs.
    pub fn new() -> Self {
        let collection = Collection::new(CollectionOptions {
            shared: false,
            system_fonts: false,
        });
        Self {
            id: NEXT_COLLECTION_ID.fetch_add(1, Ordering::Relaxed),
            generation: 0,
            font_cx: FontContext {
                collection,
                source_cache: SourceCache::default(),
            },
            layout_cx: LayoutContext::new(),
            sources: HashMap::new(),
            blobs: HashMap::new(),
            default_family: None,
            fallback_families: Vec::new(),
        }
    }

    /// Registers every face in a font file (`.ttf`, `.otf` or `.ttc`) and
    /// returns the names of the families they belong to, without duplicates.
    ///
    /// The first family ever registered becomes the default family. Returns
    /// an empty list when the data holds no usable font.
    pub fn register_font(&mut self, bytes: impl Into<Arc<[u8]>>) -> Vec<String> {
        let bytes: Arc<[u8]> = bytes.into();
        let blob = Blob::new(Arc::new(Arc::clone(&bytes)));
        let blob_id = blob.id();
        let registered = self.font_cx.collection.register_fonts(blob, None);
        if registered.is_empty() {
            return Vec::new();
        }
        self.sources.insert(blob_id, bytes);
        let mut names: Vec<String> = Vec::new();
        for (family_id, _) in &registered {
            if let Some(name) = self.font_cx.collection.family_name(*family_id)
                && !names.iter().any(|n| n == name)
            {
                names.push(name.to_owned());
            }
        }
        // Make generic sans-serif resolve to something, so styles that do not
        // name a family still find a font.
        self.font_cx
            .collection
            .append_generic_families(GenericFamily::SansSerif, registered.iter().map(|(id, _)| *id));
        if self.default_family.is_none() {
            self.default_family = names.first().cloned();
        }
        self.generation += 1;
        names
    }

    /// Sets the family used where a style names none, and as the fallback
    /// for families that do not exist or lack a character.
    pub fn set_default_family(&mut self, name: impl Into<String>) {
        self.default_family = Some(name.into());
        self.generation += 1;
    }

    /// The family used where a style names none.
    pub fn default_family(&self) -> Option<&str> {
        self.default_family.as_deref()
    }

    /// Sets the families tried, in order, for characters that a style's
    /// family, its own fallback list and the default family all lack,
    /// before any other registered font. Names of families that are not
    /// registered are skipped at layout.
    ///
    /// parley picks the font per character from the ordered family list
    /// it is given, so this is an ordered chain: the first family in it
    /// that has a glyph for a character shapes it.
    pub fn set_fallback_families<S: Into<String>>(&mut self, families: impl IntoIterator<Item = S>) {
        self.fallback_families = families.into_iter().map(Into::into).collect();
        self.generation += 1;
    }

    /// The fallback families, in order.
    pub fn fallback_families(&self) -> &[String] {
        &self.fallback_families
    }

    /// Identity and generation, used by paragraphs to know whether they must
    /// shape again.
    pub(crate) fn version(&self) -> (u64, u64) {
        (self.id, self.generation)
    }

    /// The stable [`FontBlob`] for a font parley shaped with.
    pub(crate) fn font_blob(&mut self, font: &FontData) -> FontBlob {
        let key = (font.data.id(), font.index);
        if let Some(blob) = self.blobs.get(&key) {
            return blob.clone();
        }
        let bytes = self
            .sources
            .get(&key.0)
            .cloned()
            .unwrap_or_else(|| Arc::from(font.data.data()));
        let blob = FontBlob::new(bytes, font.index);
        self.blobs.insert(key, blob.clone());
        blob
    }
}

impl Default for FontCollection {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for FontCollection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FontCollection")
            .field("id", &self.id)
            .field("generation", &self.generation)
            .field("fonts", &self.sources.len())
            .field("default_family", &self.default_family)
            .finish_non_exhaustive()
    }
}

#[cfg(feature = "test-fonts")]
impl FontCollection {
    /// A collection holding the bundled [`test_fonts`](crate::test_fonts),
    /// with [`test_fonts::FAMILY`](crate::test_fonts::FAMILY) as the default
    /// family.
    pub fn with_test_fonts() -> Self {
        let mut fonts = Self::new();
        fonts.register_font(crate::test_fonts::REGULAR);
        fonts.register_font(crate::test_fonts::BOLD);
        fonts.set_default_family(crate::test_fonts::FAMILY);
        fonts
    }
}

#[cfg(all(test, feature = "test-fonts"))]
mod tests {
    use super::*;
    use crate::test_fonts;

    #[test]
    fn registers_bundled_fonts() {
        let mut fonts = FontCollection::new();
        assert_eq!(fonts.default_family(), None);
        assert_eq!(
            fonts.register_font(test_fonts::REGULAR),
            vec![test_fonts::FAMILY.to_owned()]
        );
        assert_eq!(fonts.default_family(), Some(test_fonts::FAMILY));
        assert_eq!(
            fonts.register_font(test_fonts::BOLD),
            vec![test_fonts::FAMILY.to_owned()]
        );
    }

    #[test]
    fn garbage_registers_nothing() {
        let mut fonts = FontCollection::new();
        let (_, before) = fonts.version();
        assert!(fonts.register_font(&b"not a font"[..]).is_empty());
        assert_eq!(fonts.version().1, before);
        assert_eq!(fonts.default_family(), None);
    }

    #[test]
    fn set_default_family_bumps_generation() {
        let mut fonts = FontCollection::with_test_fonts();
        let (id, generation) = fonts.version();
        fonts.set_default_family("Other");
        assert_eq!(fonts.version(), (id, generation + 1));
        assert_ne!(FontCollection::new().version().0, id);
    }
}
