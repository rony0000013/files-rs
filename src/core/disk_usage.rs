//! Squarified Disk Usage Treemap layout & WizTree-style directory usage collector.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};
use walkdir::WalkDir;

/// High-contrast WizTree-inspired file type category for color-coding and filtering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FileTypeCategory {
    Video,
    Audio,
    Image,
    Archive,
    Document,
    Code,
    Executable,
    DiskImage,
    Database,
    Folder,
    Other,
}

impl FileTypeCategory {
    pub const ALL_FILE_CATEGORIES: [FileTypeCategory; 10] = [
        Self::Video,
        Self::Audio,
        Self::Image,
        Self::Archive,
        Self::Document,
        Self::Code,
        Self::Executable,
        Self::DiskImage,
        Self::Database,
        Self::Other,
    ];

    pub fn from_extension(ext: &str) -> Self {
        match ext.trim_start_matches('.').to_ascii_lowercase().as_str() {
            "mp4" | "mkv" | "avi" | "mov" | "webm" | "wmv" | "flv" | "m4v" | "mpg" | "mpeg"
            | "ts" => Self::Video,
            "mp3" | "flac" | "wav" | "ogg" | "m4a" | "aac" | "opus" | "wma" | "aiff" | "mid" => {
                Self::Audio
            }
            "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "svg" | "ico" | "psd" | "heic"
            | "avif" | "tiff" | "tif" | "raw" | "dng" | "cr2" | "nef" | "exr" => Self::Image,
            "zip" | "7z" | "rar" | "tar" | "gz" | "xz" | "zst" | "bz2" | "cab" | "tgz" | "lz4"
            | "br" => Self::Archive,
            "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "md" | "rtf"
            | "epub" | "csv" | "odt" | "ods" | "odp" | "log" => Self::Document,
            "rs" | "tsx" | "js" | "jsx" | "py" | "c" | "cpp" | "cc" | "h" | "hpp" | "cs"
            | "java" | "go" | "json" | "toml" | "yaml" | "yml" | "xml" | "html" | "htm"
            | "css" | "scss" | "sql" | "sh" | "ps1" | "bat" | "lua" | "zig" | "kt" | "swift"
            | "rb" | "php" | "vue" | "svelte" | "lock" | "ini" | "cfg" | "mts" | "cts" => {
                Self::Code
            }
            "exe" | "dll" | "msi" | "sys" | "cmd" | "so" | "dylib" | "app" | "apk" | "pdb"
            | "lib" | "o" | "a" | "wasm" | "class" | "jar" => Self::Executable,
            "iso" | "img" | "vhd" | "vhdx" | "vmdk" | "dmg" | "qcow2" | "wim" | "esd" | "rom"
            | "pak" => Self::DiskImage,
            "db" | "sqlite" | "sqlite3" | "mdb" | "parquet" | "gguf" | "onnx" | "safetensors"
            | "bin" | "pt" | "pth" | "ckpt" | "arrow" | "hdf5" | "h5" | "pkl" => Self::Database,
            _ => Self::Other,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Video => "Video",
            Self::Audio => "Audio",
            Self::Image => "Images",
            Self::Archive => "Archives",
            Self::Document => "Documents",
            Self::Code => "Code",
            Self::Executable => "Binaries",
            Self::DiskImage => "Disk Images",
            Self::Database => "Data & AI",
            Self::Folder => "Folders",
            Self::Other => "Other",
        }
    }

    pub fn color_rgba(self) -> u32 {
        match self {
            Self::Video => 0xD8436AFF,      // vibrant rose-crimson
            Self::Audio => 0x8E54E9FF,      // vivid violet
            Self::Image => 0x26A69AFF,      // teal cyan
            Self::Archive => 0xE68A2EFF,    // amber orange
            Self::Document => 0x3B82F6FF,   // cobalt blue
            Self::Code => 0x10B981FF,       // emerald green
            Self::Executable => 0xEF4444FF, // crimson red
            Self::DiskImage => 0xA855F7FF,  // royal purple
            Self::Database => 0xF59E0BFF,   // golden yellow
            Self::Folder => 0x2D6CDFFF,     // Fluent folder blue
            Self::Other => 0x64748BFF,      // cool slate
        }
    }

    /// Slightly darker shade for folder headers/borders in nested treemaps.
    pub fn dim_color_rgba(self) -> u32 {
        let c = self.color_rgba();
        let r = (((c >> 24) & 0xFF) as f32 * 0.55) as u32;
        let g = (((c >> 16) & 0xFF) as f32 * 0.55) as u32;
        let b = (((c >> 8) & 0xFF) as f32 * 0.55) as u32;
        (r << 24) | (g << 16) | (b << 8) | 0xFF
    }
}

#[derive(Debug, Clone)]
pub struct TreemapNode {
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
    pub is_dir: bool,
    pub share: f32,
    pub extension: String,
    pub category: FileTypeCategory,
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
        let category = FileTypeCategory::from_extension(&extension);
        Self {
            name,
            path,
            size,
            is_dir: false,
            share,
            extension,
            category,
            file_count: 1,
            folder_count: 0,
            modified,
            children: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExtensionStat {
    pub extension: String,
    pub category: FileTypeCategory,
    pub total_bytes: u64,
    pub file_count: u64,
    pub share: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CategoryStat {
    pub category: FileTypeCategory,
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
    pub category_stats: Vec<CategoryStat>,
    pub largest_files: Vec<TreemapNode>,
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

/// Collect rich WizTree-style disk usage stats for `dir`:
/// immediate child nodes with recursive sizes/counts, nested top children for treemap cushions,
/// extension & category breakdowns, and top 100 largest files.
pub fn collect_directory_usage_rich(dir: &Path) -> DiskUsageScanResult {
    let start = Instant::now();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return DiskUsageScanResult {
            root_path: dir.to_path_buf(),
            nodes: Vec::new(),
            total_bytes: 0,
            total_files: 0,
            total_folders: 0,
            scan_ms: start.elapsed().as_millis() as u64,
            extension_stats: Vec::new(),
            category_stats: Vec::new(),
            largest_files: Vec::new(),
        };
    };

    let mut ext_map: HashMap<String, (u64, u64)> = HashMap::new();
    let mut cat_map: HashMap<FileTypeCategory, (u64, u64)> = HashMap::new();
    let mut largest_files: Vec<(u64, PathBuf, String, Option<SystemTime>)> = Vec::new();
    let mut nodes: Vec<TreemapNode> = Vec::new();
    let mut total_files = 0u64;
    let mut total_folders = 0u64;

    const MAX_LARGEST: usize = 100;
    const MAX_NESTED_CHILDREN: usize = 18;

    let push_largest = |list: &mut Vec<(u64, PathBuf, String, Option<SystemTime>)>,
                        size: u64,
                        path: PathBuf,
                        name: String,
                        modified: Option<SystemTime>| {
        if size == 0 {
            return;
        }
        if list.len() < MAX_LARGEST {
            list.push((size, path, name, modified));
            if list.len() == MAX_LARGEST {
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
    };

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
            let mut dir_bytes = 0u64;
            let mut dir_files = 0u64;
            let mut dir_folders = 0u64;
            let mut dir_cat_bytes: HashMap<FileTypeCategory, u64> = HashMap::new();
            // Track immediate child sizes inside this folder for nested treemap visualization
            let mut sub_sizes: HashMap<PathBuf, (String, u64, bool, Option<SystemTime>)> =
                HashMap::new();

            for walk_entry in WalkDir::new(&path)
                .follow_links(false)
                .into_iter()
                .filter_map(|e| e.ok())
            {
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
                    if depth == 1 {
                        let sname = walk_entry.file_name().to_string_lossy().into_owned();
                        let smod = walk_entry.metadata().ok().and_then(|m| m.modified().ok());
                        sub_sizes.entry(wpath.to_path_buf()).or_insert((sname, 0, true, smod));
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

                let ext = wpath
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|s| s.to_ascii_lowercase())
                    .unwrap_or_default();
                let cat = FileTypeCategory::from_extension(&ext);
                *dir_cat_bytes.entry(cat).or_default() += size;

                let ext_entry = ext_map.entry(ext).or_insert((0, 0));
                ext_entry.0 = ext_entry.0.saturating_add(size);
                ext_entry.1 += 1;

                let cat_entry = cat_map.entry(cat).or_insert((0, 0));
                cat_entry.0 = cat_entry.0.saturating_add(size);
                cat_entry.1 += 1;

                let fname = walk_entry.file_name().to_string_lossy().into_owned();
                push_largest(&mut largest_files, size, wpath.to_path_buf(), fname.clone(), wmod);

                // Attribute size to immediate child under `path`
                if let Ok(rel) = wpath.strip_prefix(&path)
                    && let Some(first) = rel.components().next()
                {
                    let child_path = path.join(first.as_os_str());
                    let child_name = first.as_os_str().to_string_lossy().into_owned();
                    let child_is_dir = depth > 1;
                    let entry = sub_sizes
                        .entry(child_path)
                        .or_insert((child_name, 0, child_is_dir, wmod));
                    entry.1 = entry.1.saturating_add(size);
                }
            }

            // Update global folder size cache while we have exact numbers
            crate::storage::folder_size::store_cached_size(&path, dir_bytes);

            total_files += dir_files;
            total_folders += 1 + dir_folders;

            if dir_bytes == 0 {
                continue;
            }

            // Dominant category in folder determines folder accent color
            let dominant_cat = dir_cat_bytes
                .into_iter()
                .max_by_key(|(_, b)| *b)
                .map(|(c, _)| c)
                .unwrap_or(FileTypeCategory::Folder);

            let mut children_vec: Vec<TreemapNode> = sub_sizes
                .into_iter()
                .filter(|(_, (_, s, _, _))| *s > 0)
                .map(|(cp, (cname, csize, cis_dir, cmod))| {
                    let cshare = csize as f32 / dir_bytes.max(1) as f32;
                    if cis_dir {
                        TreemapNode {
                            name: cname,
                            path: cp,
                            size: csize,
                            is_dir: true,
                            share: cshare,
                            extension: String::new(),
                            category: FileTypeCategory::Folder,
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

            nodes.push(TreemapNode {
                name,
                path,
                size: dir_bytes,
                is_dir: true,
                share: 0.0,
                extension: String::new(),
                category: dominant_cat,
                file_count: dir_files,
                folder_count: dir_folders,
                modified,
                children: children_vec,
            });
        } else if ft.is_file() {
            let size = meta.map(|m| m.len()).unwrap_or(0);
            if size == 0 {
                continue;
            }
            let node = TreemapNode::new_file(name.clone(), path.clone(), size, modified, 0.0);
            let ext_entry = ext_map.entry(node.extension.clone()).or_insert((0, 0));
            ext_entry.0 = ext_entry.0.saturating_add(size);
            ext_entry.1 += 1;

            let cat_entry = cat_map.entry(node.category).or_insert((0, 0));
            cat_entry.0 = cat_entry.0.saturating_add(size);
            cat_entry.1 += 1;

            total_files += 1;
            push_largest(&mut largest_files, size, path, name, modified);
            nodes.push(node);
        }
    }

    nodes.sort_unstable_by_key(|n| std::cmp::Reverse(n.size));
    let total_bytes: u64 = nodes.iter().map(|n| n.size).sum();
    let denom = total_bytes.max(1) as f32;
    for n in &mut nodes {
        n.share = n.size as f32 / denom;
    }

    let mut extension_stats: Vec<ExtensionStat> = ext_map
        .into_iter()
        .filter(|(_, (bytes, _))| *bytes > 0)
        .map(|(ext, (bytes, count))| ExtensionStat {
            category: FileTypeCategory::from_extension(&ext),
            extension: if ext.is_empty() {
                "(no ext)".to_string()
            } else {
                format!(".{ext}")
            },
            total_bytes: bytes,
            file_count: count,
            share: bytes as f32 / denom,
        })
        .collect();
    extension_stats.sort_unstable_by_key(|s| std::cmp::Reverse(s.total_bytes));
    extension_stats.truncate(40);

    let mut category_stats: Vec<CategoryStat> = cat_map
        .into_iter()
        .filter(|(_, (bytes, _))| *bytes > 0)
        .map(|(cat, (bytes, count))| CategoryStat {
            category: cat,
            total_bytes: bytes,
            file_count: count,
            share: bytes as f32 / denom,
        })
        .collect();
    category_stats.sort_unstable_by_key(|s| std::cmp::Reverse(s.total_bytes));

    largest_files.sort_unstable_by_key(|(s, _, _, _)| std::cmp::Reverse(*s));
    let largest_nodes: Vec<TreemapNode> = largest_files
        .into_iter()
        .map(|(size, path, name, modified)| {
            TreemapNode::new_file(name, path, size, modified, size as f32 / denom)
        })
        .collect();

    DiskUsageScanResult {
        root_path: dir.to_path_buf(),
        nodes,
        total_bytes,
        total_files,
        total_folders,
        scan_ms: start.elapsed().as_millis() as u64,
        extension_stats,
        category_stats,
        largest_files: largest_nodes,
    }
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
                    share,
                    extension: String::new(),
                    category: FileTypeCategory::Folder,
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
    fn test_file_type_category_classification() {
        assert_eq!(FileTypeCategory::from_extension("mp4"), FileTypeCategory::Video);
        assert_eq!(FileTypeCategory::from_extension(".MKV"), FileTypeCategory::Video);
        assert_eq!(FileTypeCategory::from_extension("flac"), FileTypeCategory::Audio);
        assert_eq!(FileTypeCategory::from_extension("png"), FileTypeCategory::Image);
        assert_eq!(FileTypeCategory::from_extension("zip"), FileTypeCategory::Archive);
        assert_eq!(FileTypeCategory::from_extension("pdf"), FileTypeCategory::Document);
        assert_eq!(FileTypeCategory::from_extension("rs"), FileTypeCategory::Code);
        assert_eq!(FileTypeCategory::from_extension("exe"), FileTypeCategory::Executable);
        assert_eq!(FileTypeCategory::from_extension("iso"), FileTypeCategory::DiskImage);
        assert_eq!(FileTypeCategory::from_extension("gguf"), FileTypeCategory::Database);
        assert_eq!(FileTypeCategory::from_extension("unknownext"), FileTypeCategory::Other);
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
    fn test_collect_directory_usage_rich_counts_and_stats() {
        let dir = std::env::temp_dir().join(format!("files_rs_du_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let sub = dir.join("media");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("clip.mp4"), vec![0u8; 2048]).unwrap();
        std::fs::write(sub.join("song.mp3"), vec![0u8; 1024]).unwrap();
        std::fs::write(dir.join("notes.md"), vec![0u8; 512]).unwrap();

        let res = collect_directory_usage_rich(&dir);
        assert_eq!(res.total_bytes, 3584);
        assert_eq!(res.total_files, 3);
        assert_eq!(res.total_folders, 1);
        assert_eq!(res.nodes.len(), 2);
        assert_eq!(res.nodes[0].name, "media");
        assert!(res.nodes[0].is_dir);
        assert_eq!(res.nodes[0].file_count, 2);
        assert_eq!(res.nodes[0].children.len(), 2);
        assert_eq!(res.largest_files.len(), 3);
        assert_eq!(res.largest_files[0].name, "clip.mp4");
        assert!(!res.extension_stats.is_empty());
        assert!(!res.category_stats.is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
