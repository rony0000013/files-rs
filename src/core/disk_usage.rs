//! Squarified Disk Usage Treemap layout & WizTree-style parallel directory usage collector.
//!
//! Features:
//! - Deterministic per-extension coloring (top 24 extensions in a scan get guaranteed unique hues)
//! - Parallel `rayon` scanning across top-level subdirectories with batched live progress & ETA
//! - Bounded LRU scan cache (`24` entries, keyed by path + dir mtime signature) for instant re-entry
//! - Drive capacity & free-space reporting (`GetDiskFreeSpaceExW` on Windows)
//! - Deep nested child retention (`96` children per folder) for fine-grained WizTree fragments

use lru::LruCache;
use parking_lot::Mutex;
use rayon::prelude::*;
use std::collections::HashMap;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use walkdir::WalkDir;

/// Curated 24-color high-contrast WizTree-inspired palette for file extensions.
pub const EXTENSION_PALETTE: [u32; 24] = [
    0xE14A70FF, // 0  rose crimson
    0x2B9EF4FF, // 1  bright azure
    0x1DB981FF, // 2  emerald
    0xF2992EFF, // 3  tangerine
    0x9B5DE5FF, // 4  vivid violet
    0x20C2B5FF, // 5  turquoise
    0xF2C94CFF, // 6  amber gold
    0xEF5350FF, // 7  coral red
    0x5B7CFAFF, // 8  periwinkle
    0xA3D941FF, // 9  lime
    0xE060C8FF, // 10 orchid magenta
    0x3BC9DBFF, // 11 sky cyan
    0xFF7043FF, // 12 deep orange
    0x8D6E63FF, // 13 warm bronze
    0x66BB6AFF, // 14 fresh green
    0xAB47BCFF, // 15 purple
    0x29B6F6FF, // 16 light blue
    0xFFCA28FF, // 17 sunflower
    0xEC407AFF, // 18 pink
    0x26A69AFF, // 19 teal
    0x7E57C2FF, // 20 indigo violet
    0xD4E157FF, // 21 chartreuse
    0xFF8A65FF, // 22 peach
    0x78909CFF, // 23 steel blue-grey
];

pub const FREE_SPACE_COLOR: u32 = 0x2A394EFF;
pub const FOLDER_FRAME_BASE: u32 = 0x1E222DFF;

/// Deterministic palette color for an extension when not assigned a rank-unique color.
pub fn color_for_extension(ext: &str) -> u32 {
    let norm = ext.trim_start_matches('.').to_ascii_lowercase();
    if norm.is_empty() {
        return 0x607080FF;
    }
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in norm.bytes() {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    EXTENSION_PALETTE[(hash as usize) % EXTENSION_PALETTE.len()]
}

/// Darken an RGBA color for folder header/frame contrast against nested colored children.
pub fn darken_rgba(c: u32, factor: f32) -> u32 {
    let r = ((((c >> 24) & 0xFF) as f32) * factor) as u32;
    let g = ((((c >> 16) & 0xFF) as f32) * factor) as u32;
    let b = ((((c >> 8) & 0xFF) as f32) * factor) as u32;
    (r << 24) | (g << 16) | (b << 8) | 0xFF
}

/// Display label for an extension key (without leading dot, or `(no ext)`).
pub fn ext_display_label(ext: &str) -> String {
    let clean = ext.trim_start_matches('.');
    if clean.is_empty() {
        "(no ext)".to_string()
    } else {
        format!(".{}", clean.to_ascii_lowercase())
    }
}

/// Shared progress tracker updated by background `rayon` scan workers and read by the UI thread.
#[derive(Debug)]
pub struct DiskUsageScanProgress {
    pub scanned_bytes: AtomicU64,
    pub scanned_files: AtomicU64,
    pub scanned_folders: AtomicU64,
    pub estimated_total_bytes: u64,
    pub started_at: Instant,
    pub current_path: Mutex<String>,
    pub cancelled: AtomicBool,
}

impl DiskUsageScanProgress {
    pub fn new(estimated_total_bytes: u64) -> Self {
        Self {
            scanned_bytes: AtomicU64::new(0),
            scanned_files: AtomicU64::new(0),
            scanned_folders: AtomicU64::new(0),
            estimated_total_bytes,
            started_at: Instant::now(),
            current_path: Mutex::new(String::new()),
            cancelled: AtomicBool::new(false),
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    /// Fraction in `[0.0, 0.99]` if an estimate is known, else `None`.
    pub fn fraction(&self) -> Option<f32> {
        if self.estimated_total_bytes == 0 {
            return None;
        }
        let scanned = self.scanned_bytes.load(Ordering::Relaxed);
        Some((scanned as f64 / self.estimated_total_bytes as f64).clamp(0.0, 0.99) as f32)
    }

    /// Estimated remaining seconds once scan has progressed past 1% and 0.6s elapsed.
    pub fn eta_seconds(&self) -> Option<u64> {
        let elapsed = self.started_at.elapsed().as_secs_f64();
        if elapsed < 0.6 || self.estimated_total_bytes == 0 {
            return None;
        }
        let scanned = self.scanned_bytes.load(Ordering::Relaxed) as f64;
        let total = self.estimated_total_bytes as f64;
        if scanned < total * 0.01 || scanned >= total {
            return None;
        }
        let rate = scanned / elapsed;
        if rate <= 1.0 {
            return None;
        }
        Some(((total - scanned) / rate).ceil().max(1.0) as u64)
    }
}

#[derive(Debug, Clone)]
pub struct TreemapNode {
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
    pub is_dir: bool,
    pub is_free_space: bool,
    pub share: f32,
    pub extension: String,
    pub color_rgba: u32,
    pub file_count: u64,
    pub folder_count: u64,
    pub modified: Option<SystemTime>,
    /// Immediate top child nodes inside a directory (used for nested WizTree-style treemap tiles).
    pub children: Vec<TreemapNode>,
}

impl TreemapNode {
    pub fn new_file(
        name: String,
        path: PathBuf,
        size: u64,
        modified: Option<SystemTime>,
        share: f32,
    ) -> Self {
        let extension = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        let color_rgba = color_for_extension(&extension);
        Self {
            name,
            path,
            size,
            is_dir: false,
            is_free_space: false,
            share,
            extension,
            color_rgba,
            file_count: 1,
            folder_count: 0,
            modified,
            children: Vec::new(),
        }
    }

    pub fn free_space(root: &Path, free_bytes: u64, total_with_free: u64) -> Self {
        let denom = total_with_free.max(1) as f32;
        Self {
            name: "Free Space".to_string(),
            path: root.to_path_buf(),
            size: free_bytes,
            is_dir: false,
            is_free_space: true,
            share: free_bytes as f32 / denom,
            extension: String::new(),
            color_rgba: FREE_SPACE_COLOR,
            file_count: 0,
            folder_count: 0,
            modified: None,
            children: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExtensionStat {
    /// Raw lowercase extension without dot (empty string for no extension).
    pub raw_extension: String,
    /// Display label (e.g. `.mkv`, `.gguf`, `(no ext)`).
    pub extension: String,
    pub color_rgba: u32,
    pub total_bytes: u64,
    pub file_count: u64,
    pub share: f32,
}

#[derive(Debug, Clone)]
pub struct DiskUsageScanResult {
    pub root_path: PathBuf,
    pub nodes: Vec<TreemapNode>,
    pub total_bytes: u64,
    pub total_files: u64,
    pub total_folders: u64,
    pub scan_ms: u64,
    pub extension_stats: Vec<ExtensionStat>,
    pub extension_colors: HashMap<String, u32>,
    pub largest_files: Vec<TreemapNode>,
    pub drive_total_bytes: Option<u64>,
    pub drive_free_bytes: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct TreemapRect {
    pub node: TreemapNode,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub color_idx: usize,
}

/// Query `(total_bytes, free_bytes)` when `path` is a volume/drive root (e.g. `C:\`, `E:\`).
pub fn query_drive_space(path: &Path) -> Option<(u64, u64)> {
    #[cfg(windows)]
    {
        if path.parent().is_some() {
            return None;
        }
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

        let path_w: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut free_avail = 0u64;
        let mut total = 0u64;
        let mut total_free = 0u64;
        unsafe {
            if GetDiskFreeSpaceExW(
                PCWSTR(path_w.as_ptr()),
                Some(&mut free_avail),
                Some(&mut total),
                Some(&mut total_free),
            )
            .is_ok()
                && total > 0
            {
                return Some((total, total_free));
            }
        }
        None
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        None
    }
}

fn dir_cache_sig(dir: &Path) -> u64 {
    std::fs::metadata(dir)
        .ok()
        .map(|m| {
            let mtime = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            mtime ^ m.len().rotate_left(17)
        })
        .unwrap_or(0)
}

fn scan_cache() -> &'static Mutex<LruCache<PathBuf, (u64, DiskUsageScanResult)>> {
    static CACHE: OnceLock<Mutex<LruCache<PathBuf, (u64, DiskUsageScanResult)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(LruCache::new(NonZeroUsize::new(24).unwrap())))
}

/// Peek a cached scan result for `dir` if its directory mtime signature still matches.
pub fn peek_cached_scan(dir: &Path) -> Option<DiskUsageScanResult> {
    let key = dir.to_path_buf();
    let sig = dir_cache_sig(dir);
    let mut guard = scan_cache().lock();
    if let Some((cached_sig, res)) = guard.get(&key)
        && *cached_sig == sig
    {
        return Some(res.clone());
    }
    None
}

fn worst_aspect_ratio(row_areas: &[f32], side: f32) -> f32 {
    if row_areas.is_empty() || side <= 0.0 {
        return f32::INFINITY;
    }
    let sum: f32 = row_areas.iter().sum();
    if sum <= 0.0 {
        return f32::INFINITY;
    }
    let s2 = sum * sum;
    let side2 = side * side;
    let mut worst = 0.0f32;
    for &a in row_areas {
        if a <= 0.0 {
            continue;
        }
        let r1 = (side2 * a) / s2;
        let r2 = s2 / (side2 * a);
        worst = worst.max(r1.max(r2));
    }
    worst
}

/// Lay out `nodes` into `[0..width, 0..height]` using Bruls–Huizing–van Wijk squarified treemaps.
pub fn layout_squarified(nodes: Vec<TreemapNode>, width: f32, height: f32) -> Vec<TreemapRect> {
    if width <= 0.0 || height <= 0.0 {
        return Vec::new();
    }
    let mut items: Vec<(usize, TreemapNode)> = nodes
        .into_iter()
        .enumerate()
        .filter(|(_, n)| n.size > 0)
        .collect();
    if items.is_empty() {
        return Vec::new();
    }
    items.sort_unstable_by_key(|(_, n)| std::cmp::Reverse(n.size));

    let total_bytes: u64 = items.iter().map(|(_, n)| n.size).sum();
    if total_bytes == 0 {
        return Vec::new();
    }
    let total_area = width * height;
    let areas: Vec<f32> = items
        .iter()
        .map(|(_, n)| (n.size as f64 / total_bytes as f64 * total_area as f64) as f32)
        .collect();

    let mut out = Vec::with_capacity(items.len());
    let mut rx = 0.0f32;
    let mut ry = 0.0f32;
    let mut rw = width;
    let mut rh = height;
    let mut idx = 0usize;

    while idx < items.len() {
        let horizontal_row = rw >= rh;
        let side = if horizontal_row { rh } else { rw };
        let mut row_end = idx + 1;
        let mut row_areas = vec![areas[idx]];
        let mut best_worst = worst_aspect_ratio(&row_areas, side);

        while row_end < items.len() {
            row_areas.push(areas[row_end]);
            let cand_worst = worst_aspect_ratio(&row_areas, side);
            if cand_worst <= best_worst {
                best_worst = cand_worst;
                row_end += 1;
            } else {
                row_areas.pop();
                break;
            }
        }

        let row_sum: f32 = row_areas.iter().sum();
        let row_thickness = if side > 0.0 {
            (row_sum / side).min(if horizontal_row { rw } else { rh })
        } else {
            0.0
        };

        let mut cursor = if horizontal_row { ry } else { rx };
        for (offset, area) in row_areas.iter().enumerate() {
            let (orig_idx, node) = items[idx + offset].clone();
            let len = if row_thickness > 0.0 {
                area / row_thickness
            } else {
                0.0
            };
            let (x, y, w, h) = if horizontal_row {
                (rx, cursor, row_thickness, len)
            } else {
                (cursor, ry, len, row_thickness)
            };
            out.push(TreemapRect {
                node,
                x,
                y,
                w: w.max(0.0),
                h: h.max(0.0),
                color_idx: orig_idx,
            });
            cursor += len;
        }

        if horizontal_row {
            rx += row_thickness;
            rw = (rw - row_thickness).max(0.0);
        } else {
            ry += row_thickness;
            rh = (rh - row_thickness).max(0.0);
        }
        idx = row_end;
    }

    out
}

struct SubdirScanOutput {
    node: Option<TreemapNode>,
    ext_map: HashMap<String, (u64, u64)>,
    largest: Vec<(u64, PathBuf, String, Option<SystemTime>)>,
    files: u64,
    folders: u64,
}

fn push_largest(
    list: &mut Vec<(u64, PathBuf, String, Option<SystemTime>)>,
    size: u64,
    path: PathBuf,
    name: String,
    modified: Option<SystemTime>,
    max_len: usize,
) {
    if size == 0 {
        return;
    }
    if list.len() < max_len {
        list.push((size, path, name, modified));
        if list.len() == max_len {
            list.sort_unstable_by_key(|(s, _, _, _)| std::cmp::Reverse(*s));
        }
    } else if let Some(last) = list.last()
        && size > last.0
    {
        list.pop();
        let pos = list
            .binary_search_by(|(s, _, _, _)| size.cmp(s))
            .unwrap_or_else(|e| e);
        list.insert(pos, (size, path, name, modified));
    }
}

fn apply_ext_colors_recursive(node: &mut TreemapNode, ext_colors: &HashMap<String, u32>) {
    if node.is_free_space {
        node.color_rgba = FREE_SPACE_COLOR;
        return;
    }
    if node.is_dir {
        for ch in &mut node.children {
            apply_ext_colors_recursive(ch, ext_colors);
        }
        if let Some(biggest) = node.children.first() {
            node.color_rgba = darken_rgba(biggest.color_rgba, 0.48);
        } else {
            node.color_rgba = FOLDER_FRAME_BASE;
        }
    } else {
        node.color_rgba = ext_colors
            .get(&node.extension)
            .copied()
            .unwrap_or_else(|| color_for_extension(&node.extension));
    }
}

/// Collect rich WizTree-style disk usage stats for `dir` using parallel `rayon` traversal,
/// live progress reporting, and the bounded LRU scan cache.
pub fn collect_directory_usage_rich_with_progress(
    dir: &Path,
    progress: Option<Arc<DiskUsageScanProgress>>,
    force_rescan: bool,
) -> DiskUsageScanResult {
    if !force_rescan
        && let Some(cached) = peek_cached_scan(dir)
    {
        return cached;
    }

    let start = Instant::now();
    let drive_space = query_drive_space(dir);
    let (drive_total_bytes, drive_free_bytes) = match drive_space {
        Some((t, f)) => (Some(t), Some(f)),
        None => (None, None),
    };

    let Ok(rd) = std::fs::read_dir(dir) else {
        return DiskUsageScanResult {
            root_path: dir.to_path_buf(),
            nodes: Vec::new(),
            total_bytes: 0,
            total_files: 0,
            total_folders: 0,
            scan_ms: start.elapsed().as_millis() as u64,
            extension_stats: Vec::new(),
            extension_colors: HashMap::new(),
            largest_files: Vec::new(),
            drive_total_bytes,
            drive_free_bytes,
        };
    };

    const MAX_LARGEST: usize = 200;
    const MAX_NESTED_CHILDREN: usize = 96;

    let mut top_dirs: Vec<(String, PathBuf, Option<SystemTime>)> = Vec::new();
    let mut top_files: Vec<(String, PathBuf, u64, Option<SystemTime>)> = Vec::new();

    for entry in rd.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let meta = entry.metadata().ok();
        let modified = meta.as_ref().and_then(|m| m.modified().ok());
        if ft.is_dir() {
            top_dirs.push((name, path, modified));
        } else if ft.is_file() {
            let size = meta.map(|m| m.len()).unwrap_or(0);
            if size > 0 {
                top_files.push((name, path, size, modified));
            }
        }
    }

    let progress_ref = progress.as_deref();
    let dir_results: Vec<SubdirScanOutput> = top_dirs
        .into_par_iter()
        .map(|(name, path, modified)| {
            if let Some(p) = progress_ref {
                if p.is_cancelled() {
                    return SubdirScanOutput {
                        node: None,
                        ext_map: HashMap::new(),
                        largest: Vec::new(),
                        files: 0,
                        folders: 0,
                    };
                }
                *p.current_path.lock() = name.clone();
            }

            let mut dir_bytes = 0u64;
            let mut dir_files = 0u64;
            let mut dir_folders = 0u64;
            let mut batch_bytes = 0u64;
            let mut batch_files = 0u64;
            let mut batch_folders = 0u64;
            let mut ext_map: HashMap<String, (u64, u64)> = HashMap::new();
            let mut largest: Vec<(u64, PathBuf, String, Option<SystemTime>)> = Vec::new();
            let mut sub_sizes: HashMap<PathBuf, (String, u64, bool, Option<SystemTime>, String)> =
                HashMap::new();

            for walk_entry in WalkDir::new(&path)
                .follow_links(false)
                .into_iter()
                .filter_map(|e| e.ok())
            {
                if let Some(p) = progress_ref
                    && p.is_cancelled()
                {
                    break;
                }
                let depth = walk_entry.depth();
                if depth == 0 {
                    continue;
                }
                let wft = walk_entry.file_type();
                if wft.is_symlink() {
                    continue;
                }
                let wpath = walk_entry.path();
                if wft.is_dir() {
                    dir_folders += 1;
                    batch_folders += 1;
                    if depth == 1 {
                        let sname = walk_entry.file_name().to_string_lossy().into_owned();
                        let smod = walk_entry.metadata().ok().and_then(|m| m.modified().ok());
                        sub_sizes
                            .entry(wpath.to_path_buf())
                            .or_insert((sname, 0, true, smod, String::new()));
                    }
                    continue;
                }
                if !wft.is_file() {
                    continue;
                }
                let Ok(wmeta) = walk_entry.metadata() else {
                    continue;
                };
                let size = wmeta.len();
                let wmod = wmeta.modified().ok();
                dir_bytes = dir_bytes.saturating_add(size);
                dir_files += 1;
                batch_bytes = batch_bytes.saturating_add(size);
                batch_files += 1;

                if let Some(p) = progress_ref
                    && batch_files >= 64
                {
                    p.scanned_bytes.fetch_add(batch_bytes, Ordering::Relaxed);
                    p.scanned_files.fetch_add(batch_files, Ordering::Relaxed);
                    p.scanned_folders.fetch_add(batch_folders, Ordering::Relaxed);
                    batch_bytes = 0;
                    batch_files = 0;
                    batch_folders = 0;
                }

                let ext = wpath
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|s| s.to_ascii_lowercase())
                    .unwrap_or_default();
                let ext_entry = ext_map.entry(ext.clone()).or_insert((0, 0));
                ext_entry.0 = ext_entry.0.saturating_add(size);
                ext_entry.1 += 1;

                let fname = walk_entry.file_name().to_string_lossy().into_owned();
                push_largest(
                    &mut largest,
                    size,
                    wpath.to_path_buf(),
                    fname,
                    wmod,
                    MAX_LARGEST / 2,
                );

                if let Ok(rel) = wpath.strip_prefix(&path)
                    && let Some(first) = rel.components().next()
                {
                    let child_path = path.join(first.as_os_str());
                    let child_name = first.as_os_str().to_string_lossy().into_owned();
                    let child_is_dir = depth > 1;
                    let child_ext = if child_is_dir {
                        ext
                    } else {
                        String::new()
                    };
                    let entry = sub_sizes.entry(child_path).or_insert((
                        child_name,
                        0,
                        child_is_dir,
                        wmod,
                        child_ext,
                    ));
                    entry.1 = entry.1.saturating_add(size);
                }
            }

            if let Some(p) = progress_ref {
                p.scanned_bytes.fetch_add(batch_bytes, Ordering::Relaxed);
                p.scanned_files.fetch_add(batch_files, Ordering::Relaxed);
                p.scanned_folders.fetch_add(batch_folders + 1, Ordering::Relaxed);
            }

            crate::storage::folder_size::store_cached_size(&path, dir_bytes);

            let node = if dir_bytes > 0 {
                let mut children_vec: Vec<TreemapNode> = sub_sizes
                    .into_iter()
                    .filter(|(_, (_, s, _, _, _))| *s > 0)
                    .map(|(cp, (cname, csize, cis_dir, cmod, cdom_ext))| {
                        let cshare = csize as f32 / dir_bytes.max(1) as f32;
                        if cis_dir {
                            let ccol = if cdom_ext.is_empty() {
                                FOLDER_FRAME_BASE
                            } else {
                                darken_rgba(color_for_extension(&cdom_ext), 0.72)
                            };
                            TreemapNode {
                                name: cname,
                                path: cp,
                                size: csize,
                                is_dir: true,
                                is_free_space: false,
                                share: cshare,
                                extension: cdom_ext,
                                color_rgba: ccol,
                                file_count: 0,
                                folder_count: 0,
                                modified: cmod,
                                children: Vec::new(),
                            }
                        } else {
                            TreemapNode::new_file(cname, cp, csize, cmod, cshare)
                        }
                    })
                    .collect();
                children_vec.sort_unstable_by_key(|n| std::cmp::Reverse(n.size));
                children_vec.truncate(MAX_NESTED_CHILDREN);

                Some(TreemapNode {
                    name,
                    path,
                    size: dir_bytes,
                    is_dir: true,
                    is_free_space: false,
                    share: 0.0,
                    extension: String::new(),
                    color_rgba: FOLDER_FRAME_BASE,
                    file_count: dir_files,
                    folder_count: dir_folders,
                    modified,
                    children: children_vec,
                })
            } else {
                None
            };

            SubdirScanOutput {
                node,
                ext_map,
                largest,
                files: dir_files,
                folders: 1 + dir_folders,
            }
        })
        .collect();

    let mut ext_map: HashMap<String, (u64, u64)> = HashMap::new();
    let mut largest_files: Vec<(u64, PathBuf, String, Option<SystemTime>)> = Vec::new();
    let mut nodes: Vec<TreemapNode> = Vec::new();
    let mut total_files = 0u64;
    let mut total_folders = 0u64;

    for out in dir_results {
        total_files += out.files;
        total_folders += out.folders;
        for (ext, (b, c)) in out.ext_map {
            let e = ext_map.entry(ext).or_insert((0, 0));
            e.0 = e.0.saturating_add(b);
            e.1 += c;
        }
        for (s, p, n, m) in out.largest {
            push_largest(&mut largest_files, s, p, n, m, MAX_LARGEST);
        }
        if let Some(node) = out.node {
            nodes.push(node);
        }
    }

    for (name, path, size, modified) in top_files {
        let node = TreemapNode::new_file(name.clone(), path.clone(), size, modified, 0.0);
        let e = ext_map.entry(node.extension.clone()).or_insert((0, 0));
        e.0 = e.0.saturating_add(size);
        e.1 += 1;
        total_files += 1;
        push_largest(&mut largest_files, size, path, name, modified, MAX_LARGEST);
        nodes.push(node);
    }

    nodes.sort_unstable_by_key(|n| std::cmp::Reverse(n.size));
    let total_bytes: u64 = nodes.iter().map(|n| n.size).sum();
    let denom = total_bytes.max(1) as f32;
    for n in &mut nodes {
        n.share = n.size as f32 / denom;
    }

    // Assign guaranteed-unique colors to top 24 extensions by total bytes in this scan
    let mut ext_sorted: Vec<(String, (u64, u64))> = ext_map
        .into_iter()
        .filter(|(_, (bytes, _))| *bytes > 0)
        .collect();
    ext_sorted.sort_unstable_by_key(|(_, (bytes, _))| std::cmp::Reverse(*bytes));

    let mut extension_colors: HashMap<String, u32> = HashMap::with_capacity(ext_sorted.len());
    for (rank, (ext, _)) in ext_sorted.iter().enumerate() {
        let color = if rank < EXTENSION_PALETTE.len() {
            EXTENSION_PALETTE[rank]
        } else {
            color_for_extension(ext)
        };
        extension_colors.insert(ext.clone(), color);
    }

    let extension_stats: Vec<ExtensionStat> = ext_sorted
        .into_iter()
        .take(60)
        .map(|(ext, (bytes, count))| {
            let color_rgba = extension_colors
                .get(&ext)
                .copied()
                .unwrap_or_else(|| color_for_extension(&ext));
            ExtensionStat {
                extension: ext_display_label(&ext),
                raw_extension: ext,
                color_rgba,
                total_bytes: bytes,
                file_count: count,
                share: bytes as f32 / denom,
            }
        })
        .collect();

    for n in &mut nodes {
        apply_ext_colors_recursive(n, &extension_colors);
    }

    largest_files.sort_unstable_by_key(|(s, _, _, _)| std::cmp::Reverse(*s));
    let largest_nodes: Vec<TreemapNode> = largest_files
        .into_iter()
        .map(|(size, path, name, modified)| {
            let mut n = TreemapNode::new_file(name, path, size, modified, size as f32 / denom);
            n.color_rgba = extension_colors
                .get(&n.extension)
                .copied()
                .unwrap_or_else(|| color_for_extension(&n.extension));
            n
        })
        .collect();

    let result = DiskUsageScanResult {
        root_path: dir.to_path_buf(),
        nodes,
        total_bytes,
        total_files,
        total_folders,
        scan_ms: start.elapsed().as_millis() as u64,
        extension_stats,
        extension_colors,
        largest_files: largest_nodes,
        drive_total_bytes,
        drive_free_bytes,
    };

    if progress_ref.is_none_or(|p| !p.is_cancelled()) {
        let sig = dir_cache_sig(dir);
        scan_cache().lock().put(dir.to_path_buf(), (sig, result.clone()));
    }

    result
}

/// Convenience wrapper for rich directory usage collection without progress callback.
pub fn collect_directory_usage_rich(dir: &Path) -> DiskUsageScanResult {
    collect_directory_usage_rich_with_progress(dir, None, false)
}

/// Collect immediate children of `dir` with cached/computed sizes and normalized shares.
pub fn collect_directory_usage(dir: &Path) -> Vec<TreemapNode> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut raw: Vec<(String, PathBuf, u64, bool, Option<SystemTime>)> = Vec::new();
    for entry in rd.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_dir = ft.is_dir();
        let meta = entry.metadata().ok();
        let modified = meta.as_ref().and_then(|m| m.modified().ok());
        let size = if is_dir {
            crate::storage::folder_size::peek_cached_size(&path)
                .unwrap_or_else(|| crate::storage::folder_size::compute_and_store(&path))
        } else {
            meta.map(|m| m.len()).unwrap_or(0)
        };
        if size > 0 {
            raw.push((name, path, size, is_dir, modified));
        }
    }
    let total: u64 = raw.iter().map(|(_, _, s, _, _)| *s).sum();
    let denom = total.max(1) as f32;
    let mut nodes: Vec<TreemapNode> = raw
        .into_iter()
        .map(|(name, path, size, is_dir, modified)| {
            let share = size as f32 / denom;
            if is_dir {
                TreemapNode {
                    name,
                    path,
                    size,
                    is_dir: true,
                    is_free_space: false,
                    share,
                    extension: String::new(),
                    color_rgba: FOLDER_FRAME_BASE,
                    file_count: 0,
                    folder_count: 0,
                    modified,
                    children: Vec::new(),
                }
            } else {
                TreemapNode::new_file(name, path, size, modified, share)
            }
        })
        .collect();
    nodes.sort_unstable_by_key(|n| std::cmp::Reverse(n.size));
    nodes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_node(name: &str, size: u64) -> TreemapNode {
        TreemapNode::new_file(name.to_string(), PathBuf::from(name), size, None, 0.0)
    }

    #[test]
    fn test_extension_coloring_is_deterministic_and_varied() {
        assert_eq!(color_for_extension("mkv"), color_for_extension(".MKV"));
        assert_ne!(color_for_extension("mkv"), color_for_extension("jpg"));
        assert_eq!(ext_display_label("rs"), ".rs");
        assert_eq!(ext_display_label(""), "(no ext)");
    }

    #[test]
    fn test_layout_squarified_preserves_area_and_bounds() {
        let nodes = vec![
            mk_node("a.mp4", 600),
            mk_node("b.zip", 600),
            mk_node("c.rs", 400),
            mk_node("d.png", 300),
            mk_node("e.pdf", 200),
            mk_node("f.exe", 200),
            mk_node("g.bin", 100),
        ];
        let rects = layout_squarified(nodes, 800.0, 600.0);
        assert_eq!(rects.len(), 7);
        let sum_area: f32 = rects.iter().map(|r| r.w * r.h).sum();
        assert!((sum_area - 480_000.0).abs() < 10.0);
        for r in &rects {
            assert!(r.x >= 0.0 && r.y >= 0.0);
            assert!(r.x + r.w <= 800.5);
            assert!(r.y + r.h <= 600.5);
        }
    }

    #[test]
    fn test_layout_squarified_empty_and_zero_sizes() {
        assert!(layout_squarified(Vec::new(), 100.0, 100.0).is_empty());
        assert!(layout_squarified(vec![mk_node("z", 0)], 100.0, 100.0).is_empty());
        assert!(layout_squarified(vec![mk_node("a", 10)], 0.0, 100.0).is_empty());
    }

    #[test]
    fn test_collect_directory_usage_rich_assigns_unique_ext_colors_and_caches() {
        let dir = std::env::temp_dir().join(format!("files_rs_du_test2_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let sub = dir.join("media");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("clip.mkv"), vec![0u8; 2048]).unwrap();
        std::fs::write(sub.join("song.mp3"), vec![0u8; 1024]).unwrap();
        std::fs::write(dir.join("notes.md"), vec![0u8; 512]).unwrap();

        let res = collect_directory_usage_rich_with_progress(&dir, None, true);
        assert_eq!(res.total_bytes, 3584);
        assert_eq!(res.total_files, 3);
        assert_eq!(res.total_folders, 1);
        assert_eq!(res.extension_stats.len(), 3);
        // Top 3 extensions must have distinct colors from the palette
        assert_ne!(res.extension_stats[0].color_rgba, res.extension_stats[1].color_rgba);
        assert_ne!(res.extension_stats[1].color_rgba, res.extension_stats[2].color_rgba);
        assert!(peek_cached_scan(&dir).is_some());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
