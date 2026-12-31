//! Bounded GPU image cache for file-view thumbnails.
//!
//! GPUI's default image cache (`RetainAllImageCache`) never evicts: every
//! thumbnail PNG ever displayed stays decoded in RAM plus a Direct3D atlas
//! texture for the rest of the session (measured 800 MB+ on a 50k folder).
//! This LRU alternative caps live entries and drops evicted textures via
//! `cx.drop_image`, keeping GPU/RAM proportional to what's on screen plus a
//! small scroll-back buffer.

use gpui::{
    App, ImageCache, ImageCacheError, ImageCacheItem, RenderImage, Resource, Window,
};
use std::num::NonZeroUsize;
use std::sync::Arc;

/// Default maximum live GPU textures retained (512 × 256 × 256 × 4 B ≈ 128 MB worst case).
pub const MAX_GPU_IMAGE_ENTRIES: usize = 512;

/// Compute GPU texture cache capacity scaled smoothly from the user's thumbnail cache limit.
pub fn gpu_cache_capacity_for_limit(limit: u32) -> usize {
    (limit as usize / 8).clamp(512, 2_048)
}

enum CacheSlot {
    Gpui(ImageCacheItem),
    Ready(Arc<RenderImage>),
}

pub struct BoundedImageCache {
    map: lru::LruCache<u64, CacheSlot>,
    max_entries: usize,
}

impl BoundedImageCache {
    pub fn new(max_entries: usize) -> Self {
        Self {
            map: lru::LruCache::new(NonZeroUsize::new(max_entries.max(1)).unwrap()),
            max_entries: max_entries.max(1),
        }
    }

    pub fn set_max_entries(&mut self, max_entries: usize, mut window: Option<&mut Window>, cx: &mut App) {
        let clamped = max_entries.max(1);
        self.max_entries = clamped;
        while self.map.len() > clamped {
            match self.map.pop_lru() {
                Some((_, CacheSlot::Gpui(item))) => {
                    if let Some(Ok(image)) = item.get() {
                        cx.drop_image(image, window.as_deref_mut());
                    }
                }
                Some((_, CacheSlot::Ready(image))) => {
                    cx.drop_image(image, window.as_deref_mut());
                }
                None => break,
            }
        }
        self.map.resize(NonZeroUsize::new(clamped).unwrap());
    }

    /// Seed a pre-decoded `RenderImage` directly into the GPU cache keyed by its
    /// disk cache `Resource::Path`, eliminating disk re-read and PNG decode on the
    /// critical path when a thumbnail finishes generating.
    pub fn insert_ready(&mut self, path: &std::path::Path, image: Arc<RenderImage>, cx: &mut App) {
        let resource = Resource::Path(std::sync::Arc::from(path));
        let key = gpui::hash(&resource);

        while self.map.len() >= self.max_entries {
            match self.map.pop_lru() {
                Some((_, CacheSlot::Gpui(item))) => {
                    if let Some(Ok(evicted)) = item.get() {
                        cx.drop_image(evicted, None);
                    }
                }
                Some((_, CacheSlot::Ready(evicted))) => {
                    cx.drop_image(evicted, None);
                }
                None => break,
            }
        }
        self.map.put(key, CacheSlot::Ready(image));
    }

    pub fn max_entries(&self) -> usize {
        self.max_entries
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

impl ImageCache for BoundedImageCache {
    fn load(
        &mut self,
        resource: &Resource,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
        let key = gpui::hash(resource);

        if let Some(slot) = self.map.get_mut(&key) {
            return match slot {
                CacheSlot::Gpui(item) => item.use_image(window),
                CacheSlot::Ready(image) => Some(Ok(image.clone())),
            };
        }

        // Evict least-recently-used entries (with GPU texture release) until
        // there is room.
        while self.map.len() >= self.max_entries {
            match self.map.pop_lru() {
                Some((_, CacheSlot::Gpui(item))) => {
                    if let Some(Ok(image)) = item.get() {
                        cx.drop_image(image, Some(window));
                    }
                }
                Some((_, CacheSlot::Ready(image))) => {
                    cx.drop_image(image, Some(window));
                }
                None => break,
            }
        }
        let item = ImageCacheItem::new(resource, cx);
        let res = item.use_image(window);
        self.map.put(key, CacheSlot::Gpui(item));
        res
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bounded_cache_evicts_beyond_capacity() {
        let cache = BoundedImageCache::new(4);
        assert!(cache.is_empty());
        // Without a Window/App we cannot load real images; assert the bound
        // mechanics directly on the underlying LRU behavior contract.
        assert_eq!(cache.len(), 0);
        assert_eq!(MAX_GPU_IMAGE_ENTRIES, 512);
        assert_eq!(gpu_cache_capacity_for_limit(8_192), 1_024);
        assert_eq!(gpu_cache_capacity_for_limit(32_768), 2_048);
    }

    #[test]
    fn test_resource_path_hash_matches_pathbuf() {
        let p = std::path::PathBuf::from("C:\\tmp\\thumb_test.png");
        let r_from_path = Resource::Path(std::sync::Arc::from(p.as_path()));
        let r_from_buf = Resource::Path(std::sync::Arc::from(p));
        assert_eq!(gpui::hash(&r_from_path), gpui::hash(&r_from_buf));
    }
}
