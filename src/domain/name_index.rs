//! Compact string-interned global filename index for sub-second drive-wide search.

use nucleo::{Config, Matcher, Utf32Str};
use parking_lot::RwLock;
use rustc_hash::FxHashMap;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const INDEX_MAGIC: &[u8; 8] = b"FRNI0001";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IndexedEntry {
    /// Index into `GlobalNameIndex::entries` (`u32::MAX` for drive/top-level roots).
    pub parent_idx: u32,
    /// Index into `GlobalNameIndex::interned_names`.
    pub name_id: u32,
    pub is_dir: bool,
}

#[derive(Default)]
pub struct GlobalNameIndex {
    interned_names: Vec<String>,
    name_to_id: FxHashMap<String, u32>,
    entries: Vec<IndexedEntry>,
    ready: bool,
}

impl GlobalNameIndex {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_ready(&self) -> bool {
        self.ready && !self.entries.is_empty()
    }

    pub fn entry_count(&self) -> usize {
        self.entries.len()
    }

    pub fn unique_name_count(&self) -> usize {
        self.interned_names.len()
    }

    pub fn clear(&mut self) {
        self.interned_names.clear();
        self.name_to_id.clear();
        self.entries.clear();
        self.ready = false;
    }

    /// Merge all entries from `other` into `self` without overwriting existing drives.
    pub fn merge_from(&mut self, other: &GlobalNameIndex) {
        if other.entries.is_empty() {
            return;
        }
        let base_offset = self.entries.len() as u32;
        self.entries.reserve(other.entries.len());
        for e in &other.entries {
            let Some(name) = other.interned_names.get(e.name_id as usize) else {
                continue;
            };
            let name_id = self.intern(name);
            let parent_idx = if e.parent_idx == u32::MAX {
                u32::MAX
            } else {
                base_offset + e.parent_idx
            };
            self.entries.push(IndexedEntry {
                parent_idx,
                name_id,
                is_dir: e.is_dir,
            });
        }
        self.ready = true;
    }

    pub fn mark_ready(&mut self) {
        self.ready = true;
    }

    pub fn intern(&mut self, name: &str) -> u32 {
        if let Some(&id) = self.name_to_id.get(name) {
            return id;
        }
        let id = self.interned_names.len() as u32;
        let owned = name.to_string();
        self.interned_names.push(owned.clone());
        self.name_to_id.insert(owned, id);
        id
    }

    /// Add a root or child entry and return its `entry_idx`.
    pub fn push_entry(&mut self, parent_idx: u32, name: &str, is_dir: bool) -> u32 {
        let name_id = self.intern(name);
        let idx = self.entries.len() as u32;
        self.entries.push(IndexedEntry {
            parent_idx,
            name_id,
            is_dir,
        });
        idx
    }

    /// Reconstruct the full `PathBuf` for an entry index by walking `parent_idx` links.
    pub fn reconstruct_path(&self, mut idx: u32) -> Option<PathBuf> {
        let mut segments: Vec<&str> = Vec::with_capacity(8);
        let mut depth = 0usize;
        while idx != u32::MAX {
            if depth > 128 {
                return None;
            }
            depth += 1;
            let entry = self.entries.get(idx as usize)?;
            let name = self.interned_names.get(entry.name_id as usize)?;
            segments.push(name.as_str());
            idx = entry.parent_idx;
        }
        if segments.is_empty() {
            return None;
        }
        let mut path = PathBuf::from(segments.pop().unwrap());
        while let Some(seg) = segments.pop() {
            path.push(seg);
        }
        Some(path)
    }

    /// Search interned names first (case-insensitive substring + `nucleo` fuzzy),
    /// then reconstruct paths only for top-ranked matching entries.
    pub fn search(&self, query: &str, scope_root: Option<&Path>, limit: usize) -> Vec<PathBuf> {
        let q = query.trim();
        if q.is_empty() || limit == 0 || self.entries.is_empty() {
            return Vec::new();
        }
        let q_lower = q.to_ascii_lowercase();
        let mut matcher = Matcher::new(Config::DEFAULT);
        let mut haystack_buf: Vec<char> = Vec::new();
        let needle_chars: Vec<char> = q_lower.chars().collect();
        let needle = Utf32Str::Unicode(&needle_chars);

        let mut matched_names: FxHashMap<u32, u32> = FxHashMap::default();
        for (id, name) in self.interned_names.iter().enumerate() {
            let lower = name.to_ascii_lowercase();
            if lower == q_lower {
                matched_names.insert(id as u32, 10_000);
            } else if lower.starts_with(&q_lower) {
                matched_names.insert(id as u32, 5_000);
            } else if lower.contains(&q_lower) {
                matched_names.insert(id as u32, 2_500);
            } else if q_lower.len() >= 2 {
                haystack_buf.clear();
                haystack_buf.extend(lower.chars());
                let hay = Utf32Str::Unicode(&haystack_buf);
                if let Some(score) = matcher.fuzzy_match(hay, needle) {
                    matched_names.insert(id as u32, u32::from(score));
                }
            }
        }

        if matched_names.is_empty() {
            return Vec::new();
        }

        let mut candidates: Vec<(u32, u32)> = Vec::new();
        for (idx, entry) in self.entries.iter().enumerate() {
            if entry.parent_idx == u32::MAX {
                continue;
            }
            if let Some(&score) = matched_names.get(&entry.name_id) {
                candidates.push((score, idx as u32));
            }
        }

        candidates.sort_unstable_by_key(|c| std::cmp::Reverse(c.0));

        let scope_lower = scope_root.map(|s| s.to_string_lossy().to_ascii_lowercase());
        let mut results = Vec::with_capacity(limit.min(candidates.len()));
        for (_, idx) in candidates {
            if results.len() >= limit {
                break;
            }
            if let Some(full) = self.reconstruct_path(idx) {
                if let Some(ref scope) = scope_lower
                    && !full.to_string_lossy().to_ascii_lowercase().starts_with(scope)
                {
                    continue;
                }
                results.push(full);
            }
        }
        results
    }

    pub fn save_to_disk(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("bin.tmp");
        let file = std::fs::File::create(&tmp)?;
        let mut w = BufWriter::new(file);
        w.write_all(INDEX_MAGIC)?;
        w.write_all(&(self.interned_names.len() as u32).to_le_bytes())?;
        for s in &self.interned_names {
            let b = s.as_bytes();
            w.write_all(&(b.len() as u32).to_le_bytes())?;
            w.write_all(b)?;
        }
        w.write_all(&(self.entries.len() as u32).to_le_bytes())?;
        for e in &self.entries {
            w.write_all(&e.parent_idx.to_le_bytes())?;
            w.write_all(&e.name_id.to_le_bytes())?;
            w.write_all(&[u8::from(e.is_dir)])?;
        }
        w.flush()?;
        drop(w);
        std::fs::rename(tmp, path)?;
        Ok(())
    }

    pub fn load_from_disk(&mut self, path: &Path) -> std::io::Result<()> {
        let file = std::fs::File::open(path)?;
        let mut r = BufReader::new(file);
        let mut magic = [0u8; 8];
        r.read_exact(&mut magic)?;
        if &magic != INDEX_MAGIC {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "invalid name index header",
            ));
        }
        let mut u32_buf = [0u8; 4];
        r.read_exact(&mut u32_buf)?;
        let name_count = u32::from_le_bytes(u32_buf) as usize;
        let mut interned_names = Vec::with_capacity(name_count.min(1_000_000));
        let mut name_to_id = FxHashMap::with_capacity_and_hasher(
            name_count.min(1_000_000),
            Default::default(),
        );
        for id in 0..name_count {
            r.read_exact(&mut u32_buf)?;
            let len = u32::from_le_bytes(u32_buf) as usize;
            if len > 65_536 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "corrupt interned name length",
                ));
            }
            let mut sbuf = vec![0u8; len];
            r.read_exact(&mut sbuf)?;
            let s = String::from_utf8_lossy(&sbuf).into_owned();
            name_to_id.insert(s.clone(), id as u32);
            interned_names.push(s);
        }

        r.read_exact(&mut u32_buf)?;
        let entry_count = u32::from_le_bytes(u32_buf) as usize;
        let mut entries = Vec::with_capacity(entry_count.min(2_000_000));
        let mut flag = [0u8; 1];
        for _ in 0..entry_count {
            r.read_exact(&mut u32_buf)?;
            let parent_idx = u32::from_le_bytes(u32_buf);
            r.read_exact(&mut u32_buf)?;
            let name_id = u32::from_le_bytes(u32_buf);
            r.read_exact(&mut flag)?;
            entries.push(IndexedEntry {
                parent_idx,
                name_id,
                is_dir: flag[0] != 0,
            });
        }

        self.interned_names = interned_names;
        self.name_to_id = name_to_id;
        self.entries = entries;
        self.ready = !self.entries.is_empty();
        Ok(())
    }
}

/// Returns `true` for noisy cache/build directories skipped during background drive indexing.
pub fn should_skip_dir_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "node_modules" | ".git" | "target" | "$recycle.bin" | "winsxs" | "system volume information"
    )
}

pub fn default_index_cache_path() -> PathBuf {
    let mut base = dirs::cache_dir().unwrap_or_else(std::env::temp_dir);
    base.push("files-rs");
    base.push("name_index.bin");
    base
}

pub fn global_name_index() -> &'static RwLock<GlobalNameIndex> {
    static INDEX: OnceLock<RwLock<GlobalNameIndex>> = OnceLock::new();
    INDEX.get_or_init(|| RwLock::new(GlobalNameIndex::new()))
}

pub fn search_global(query: &str, scope_root: Option<&Path>, limit: usize) -> Vec<PathBuf> {
    global_name_index().read().search(query, scope_root, limit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_name_index_interning_and_search() {
        let mut idx = GlobalNameIndex::new();
        let root = idx.push_entry(u32::MAX, "C:\\", true);
        let users = idx.push_entry(root, "Users", true);
        let docs = idx.push_entry(users, "Documents", true);
        let _r1 = idx.push_entry(docs, "annual_report_2026.pdf", false);
        let _r2 = idx.push_entry(users, "annual_report_2026.pdf", false);
        idx.mark_ready();

        assert_eq!(idx.entry_count(), 5);
        // "annual_report_2026.pdf" is interned once
        assert_eq!(idx.unique_name_count(), 4);

        let hits = idx.search("annual_report", None, 10);
        assert_eq!(hits.len(), 2);

        let scoped = idx.search("annual_report", Some(Path::new("C:\\Users\\Documents")), 10);
        assert_eq!(scoped.len(), 1);
        assert_eq!(
            scoped[0],
            PathBuf::from("C:\\Users\\Documents\\annual_report_2026.pdf")
        );
    }

    #[test]
    fn test_name_index_save_and_load_roundtrip() {
        let dir = TempDir::new().unwrap();
        let bin_path = dir.path().join("name_index.bin");

        let mut idx = GlobalNameIndex::new();
        let root = idx.push_entry(u32::MAX, "D:\\", true);
        let proj = idx.push_entry(root, "Projects", true);
        let _f = idx.push_entry(proj, "main.rs", false);
        idx.mark_ready();
        idx.save_to_disk(&bin_path).unwrap();

        let mut loaded = GlobalNameIndex::new();
        loaded.load_from_disk(&bin_path).unwrap();
        assert!(loaded.is_ready());
        assert_eq!(loaded.entry_count(), 3);
        let hits = loaded.search("main.rs", None, 10);
        assert_eq!(hits, vec![PathBuf::from("D:\\Projects\\main.rs")]);
    }
}
