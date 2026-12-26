//! [`ImageCache`]: a least-recently-used cache bounded by count and bytes.

use std::collections::{BTreeMap, HashMap};
use std::hash::Hash;
use std::sync::Arc;

use molt_paint::Image;

use crate::DecodedImage;

/// Flutter's default `ImageCache.maximumSize`: 1000 entries.
pub const DEFAULT_MAX_ENTRIES: usize = 1000;

/// Flutter's default `ImageCache.maximumSizeBytes`: 100 MiB.
pub const DEFAULT_MAX_BYTES: usize = 100 << 20;

/// How many bytes a cached value costs.
pub trait ByteSize {
    /// The bytes this value keeps alive.
    fn byte_size(&self) -> usize;
}

impl ByteSize for DecodedImage {
    fn byte_size(&self) -> usize {
        DecodedImage::byte_size(self)
    }
}

impl ByteSize for Image {
    fn byte_size(&self) -> usize {
        self.data().len()
    }
}

impl<T: ByteSize + ?Sized> ByteSize for Arc<T> {
    fn byte_size(&self) -> usize {
        (**self).byte_size()
    }
}

#[derive(Debug)]
struct Entry<V> {
    value: V,
    bytes: usize,
    stamp: u64,
}

/// A cache of decoded images, keyed by a caller-chosen key, that evicts the
/// least recently used entries once it holds more than
/// [`maximum_size`](Self::maximum_size) entries or more than
/// [`maximum_size_bytes`](Self::maximum_size_bytes) bytes.
///
/// The part of Flutter's `ImageCache` that keeps finished images: the
/// "pending" and "live" image tracking belongs to the asynchronous loading
/// that the widget layer will add. It knows nothing about time or threads;
/// it is a plain owned value meant to live as a service (for example in
/// `RenderTree::insert_service` or the widget layer's equivalent).
///
/// Values are usually `Arc<DecodedImage>`, so a hit is a cheap clone. Any
/// value with a [`ByteSize`] works.
#[derive(Debug)]
pub struct ImageCache<K, V = Arc<DecodedImage>> {
    entries: HashMap<K, Entry<V>>,
    /// Recency order: oldest stamp first.
    order: BTreeMap<u64, K>,
    next_stamp: u64,
    current_bytes: usize,
    max_entries: usize,
    max_bytes: usize,
}

impl<K: Eq + Hash + Clone, V: Clone + ByteSize> Default for ImageCache<K, V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: Eq + Hash + Clone, V: Clone + ByteSize> ImageCache<K, V> {
    /// An empty cache with Flutter's limits: 1000 entries, 100 MiB.
    pub fn new() -> Self {
        Self::with_limits(DEFAULT_MAX_ENTRIES, DEFAULT_MAX_BYTES)
    }

    /// An empty cache with the given limits. A limit of zero disables
    /// caching.
    pub fn with_limits(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            entries: HashMap::new(),
            order: BTreeMap::new(),
            next_stamp: 0,
            current_bytes: 0,
            max_entries,
            max_bytes,
        }
    }

    /// The most entries kept.
    pub fn maximum_size(&self) -> usize {
        self.max_entries
    }

    /// Changes the most entries kept, evicting the oldest as needed. Zero
    /// empties the cache and disables it.
    pub fn set_maximum_size(&mut self, max_entries: usize) {
        self.max_entries = max_entries;
        self.evict();
    }

    /// The most bytes kept.
    pub fn maximum_size_bytes(&self) -> usize {
        self.max_bytes
    }

    /// Changes the most bytes kept, evicting the oldest as needed. Zero
    /// empties the cache and disables it.
    pub fn set_maximum_size_bytes(&mut self, max_bytes: usize) {
        self.max_bytes = max_bytes;
        self.evict();
    }

    /// The number of entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the cache holds nothing.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The bytes held, the sum of [`ByteSize::byte_size`] over the entries.
    pub fn current_size_bytes(&self) -> usize {
        self.current_bytes
    }

    /// Whether `key` is cached. Does not count as a use.
    pub fn contains_key(&self, key: &K) -> bool {
        self.entries.contains_key(key)
    }

    /// The value for `key`, marking it most recently used.
    pub fn get(&mut self, key: &K) -> Option<V> {
        let stamp = self.next_stamp;
        let entry = self.entries.get_mut(key)?;
        self.order.remove(&entry.stamp);
        entry.stamp = stamp;
        self.order.insert(stamp, key.clone());
        self.next_stamp += 1;
        Some(entry.value.clone())
    }

    /// Caches `value` under `key` as the most recently used entry,
    /// replacing any earlier value, then evicts the least recently used
    /// entries until both limits hold.
    ///
    /// As in Flutter, a value larger than the whole byte budget raises the
    /// budget to its size plus 1000 bytes rather than being dropped, so the
    /// image just loaded stays cached. With either limit at zero nothing is
    /// cached.
    pub fn insert(&mut self, key: K, value: V) {
        self.remove(&key);
        if self.max_entries == 0 || self.max_bytes == 0 {
            return;
        }
        let bytes = value.byte_size();
        if bytes > self.max_bytes {
            self.max_bytes = bytes.saturating_add(1000);
        }
        let stamp = self.next_stamp;
        self.next_stamp += 1;
        self.order.insert(stamp, key.clone());
        self.current_bytes += bytes;
        self.entries.insert(key, Entry { value, bytes, stamp });
        self.evict();
    }

    /// The cached value for `key`, or `load()`'s value, cached on success.
    ///
    /// # Errors
    ///
    /// Whatever `load` returns; nothing is cached then.
    pub fn get_or_insert_with<E>(&mut self, key: K, load: impl FnOnce() -> Result<V, E>) -> Result<V, E> {
        if let Some(value) = self.get(&key) {
            return Ok(value);
        }
        let value = load()?;
        self.insert(key, value.clone());
        Ok(value)
    }

    /// Removes `key`, returning its value.
    pub fn remove(&mut self, key: &K) -> Option<V> {
        let entry = self.entries.remove(key)?;
        self.order.remove(&entry.stamp);
        self.current_bytes -= entry.bytes;
        Some(entry.value)
    }

    /// Removes everything. The limits stay.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
        self.current_bytes = 0;
    }

    /// The keys from least to most recently used.
    pub fn keys_by_recency(&self) -> impl Iterator<Item = &K> {
        self.order.values()
    }

    /// Drops the least recently used entries until both limits hold.
    fn evict(&mut self) {
        while self.entries.len() > self.max_entries || self.current_bytes > self.max_bytes {
            let Some((_, key)) = self.order.pop_first() else {
                break;
            };
            if let Some(entry) = self.entries.remove(&key) {
                self.current_bytes -= entry.bytes;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A value that costs exactly its number of bytes.
    #[derive(Clone, Debug, PartialEq)]
    struct Blob(usize);

    impl ByteSize for Blob {
        fn byte_size(&self) -> usize {
            self.0
        }
    }

    fn keys(cache: &ImageCache<&'static str, Blob>) -> Vec<&'static str> {
        cache.keys_by_recency().copied().collect()
    }

    #[test]
    fn defaults_match_flutter() {
        let cache: ImageCache<u32> = ImageCache::new();
        assert_eq!(cache.maximum_size(), 1000);
        assert_eq!(cache.maximum_size_bytes(), 100 * 1024 * 1024);
        assert!(cache.is_empty());
    }

    #[test]
    fn evicts_least_recently_used_by_count() {
        let mut cache = ImageCache::with_limits(3, 1000);
        cache.insert("a", Blob(1));
        cache.insert("b", Blob(1));
        cache.insert("c", Blob(1));
        // Touch "a": "b" is now the oldest.
        assert_eq!(cache.get(&"a"), Some(Blob(1)));
        assert_eq!(keys(&cache), ["b", "c", "a"]);
        cache.insert("d", Blob(1));
        assert_eq!(keys(&cache), ["c", "a", "d"]);
        assert!(!cache.contains_key(&"b"));
        assert_eq!(cache.len(), 3);
        assert_eq!(cache.current_size_bytes(), 3);
        // A miss does not change the order.
        assert_eq!(cache.get(&"b"), None);
        assert_eq!(keys(&cache), ["c", "a", "d"]);
    }

    #[test]
    fn evicts_by_bytes_and_accounts_exactly() {
        let mut cache = ImageCache::with_limits(100, 100);
        cache.insert("a", Blob(40));
        cache.insert("b", Blob(40));
        assert_eq!(cache.current_size_bytes(), 80);
        cache.insert("c", Blob(30));
        // 110 > 100: "a" goes.
        assert_eq!(keys(&cache), ["b", "c"]);
        assert_eq!(cache.current_size_bytes(), 70);
        // Replacing a value replaces its bytes and makes it newest.
        cache.insert("b", Blob(10));
        assert_eq!(keys(&cache), ["c", "b"]);
        assert_eq!(cache.current_size_bytes(), 40);
        assert_eq!(cache.remove(&"c"), Some(Blob(30)));
        assert_eq!(cache.current_size_bytes(), 10);
        assert_eq!(cache.remove(&"c"), None);
        cache.set_maximum_size_bytes(5);
        assert!(cache.is_empty());
        assert_eq!(cache.current_size_bytes(), 0);
    }

    #[test]
    fn oversized_value_grows_the_budget_like_flutter() {
        let mut cache = ImageCache::with_limits(10, 100);
        cache.insert("small", Blob(50));
        cache.insert("huge", Blob(500));
        assert_eq!(cache.maximum_size_bytes(), 1500);
        assert_eq!(keys(&cache), ["small", "huge"]);
        assert_eq!(cache.current_size_bytes(), 550);
    }

    #[test]
    fn zero_limits_disable_caching() {
        let mut cache = ImageCache::with_limits(0, 100);
        cache.insert("a", Blob(1));
        assert!(cache.is_empty());
        let mut cache = ImageCache::with_limits(10, 100);
        cache.insert("a", Blob(1));
        cache.set_maximum_size(0);
        assert!(cache.is_empty());
        cache.set_maximum_size(10);
        cache.insert("a", Blob(1));
        cache.clear();
        assert_eq!((cache.len(), cache.current_size_bytes()), (0, 0));
        assert_eq!(cache.maximum_size(), 10);
    }

    #[test]
    fn get_or_insert_with_caches_success_only() {
        let mut cache = ImageCache::with_limits(10, 100);
        let loaded: Result<Blob, &str> = cache.get_or_insert_with("a", || Ok(Blob(3)));
        assert_eq!(loaded, Ok(Blob(3)));
        let again: Result<Blob, &str> = cache.get_or_insert_with("a", || Err("not called"));
        assert_eq!(again, Ok(Blob(3)));
        let failed: Result<Blob, &str> = cache.get_or_insert_with("b", || Err("boom"));
        assert_eq!(failed, Err("boom"));
        assert!(!cache.contains_key(&"b"));
    }
}
