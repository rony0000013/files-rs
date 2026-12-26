//! Recursive directory comparison and non-destructive two-way folder sync.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::UNIX_EPOCH;

/// Comparison status for a relative file path across left and right directories.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncEntryStatus {
    OnlyLeft,
    OnlyRight,
    NewerLeft,
    NewerRight,
    SizeDiffers,
    Identical,
}

impl SyncEntryStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::OnlyLeft => "Only in Left",
            Self::OnlyRight => "Only in Right",
            Self::NewerLeft => "Newer in Left",
            Self::NewerRight => "Newer in Right",
            Self::SizeDiffers => "Size Differs",
            Self::Identical => "Identical",
        }
    }
}

/// Single file entry in a recursive directory comparison report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncEntry {
    pub rel_path: String,
    pub status: SyncEntryStatus,
    pub left_size: Option<u64>,
    pub right_size: Option<u64>,
    pub left_modified_secs: Option<u64>,
    pub right_modified_secs: Option<u64>,
}

/// Aggregated result of comparing two directory trees.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderDiffReport {
    pub entries: Vec<SyncEntry>,
    pub only_left: usize,
    pub only_right: usize,
    pub newer_left: usize,
    pub newer_right: usize,
    pub size_differs: usize,
    pub identical: usize,
    pub truncated: bool,
}

impl FolderDiffReport {
    pub fn total_differences(&self) -> usize {
        self.only_left + self.only_right + self.newer_left + self.newer_right + self.size_differs
    }
}

/// Sync strategy for `execute_sync`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncDirection {
    /// Copy files missing or newer in left to right (non-destructive).
    MirrorLeftToRight,
    /// Copy files missing or newer in right to left (non-destructive).
    MirrorRightToLeft,
    /// Copy missing files both ways and update older files with newer copies.
    TwoWayNewest,
}

/// Outcome counts returned after executing a sync operation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncExecutionSummary {
    pub copied: usize,
    pub updated: usize,
    pub skipped: usize,
    pub errors: Vec<String>,
}

#[derive(Clone, Copy, Debug)]
struct FileMeta {
    size: u64,
    modified_secs: Option<u64>,
}

/// FAT/NTFS timestamp jitter tolerance (2 seconds).
const MTIME_TOLERANCE_SECS: u64 = 2;

fn walk_dir_files(
    root: &Path,
    current: &Path,
    max_entries: usize,
    map: &mut BTreeMap<String, FileMeta>,
    truncated: &mut bool,
) {
    let Ok(entries) = fs::read_dir(current) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        if map.len() >= max_entries {
            *truncated = true;
            return;
        }
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let p = entry.path();
        if ft.is_dir() {
            walk_dir_files(root, &p, max_entries, map, truncated);
        } else if ft.is_file() {
            let Ok(rel) = p.strip_prefix(root) else {
                continue;
            };
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let modified_secs = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs());
            map.insert(
                rel_str,
                FileMeta {
                    size: meta.len(),
                    modified_secs,
                },
            );
        }
    }
}

fn collect_files(root: &Path, max_entries: usize) -> Result<(BTreeMap<String, FileMeta>, bool), String> {
    if !root.exists() {
        return Err(format!("Directory does not exist: {}", root.display()));
    }
    if !root.is_dir() {
        return Err(format!("Path is not a directory: {}", root.display()));
    }

    let mut map = BTreeMap::new();
    let mut truncated = false;
    walk_dir_files(root, root, max_entries, &mut map, &mut truncated);
    Ok((map, truncated))
}

/// Recursively compare `left` and `right` directories, up to `max_entries` files per side.
pub fn compare_directories(
    left: &Path,
    right: &Path,
    max_entries: usize,
) -> Result<FolderDiffReport, String> {
    let cap = max_entries.max(1);
    let (left_map, left_trunc) = collect_files(left, cap)?;
    let (right_map, right_trunc) = collect_files(right, cap)?;

    let mut report = FolderDiffReport {
        entries: Vec::new(),
        only_left: 0,
        only_right: 0,
        newer_left: 0,
        newer_right: 0,
        size_differs: 0,
        identical: 0,
        truncated: left_trunc || right_trunc,
    };

    for (rel, lm) in &left_map {
        match right_map.get(rel) {
            None => {
                report.only_left += 1;
                report.entries.push(SyncEntry {
                    rel_path: rel.clone(),
                    status: SyncEntryStatus::OnlyLeft,
                    left_size: Some(lm.size),
                    right_size: None,
                    left_modified_secs: lm.modified_secs,
                    right_modified_secs: None,
                });
            }
            Some(rm) => {
                let status = classify_pair(*lm, *rm);
                match status {
                    SyncEntryStatus::NewerLeft => report.newer_left += 1,
                    SyncEntryStatus::NewerRight => report.newer_right += 1,
                    SyncEntryStatus::SizeDiffers => report.size_differs += 1,
                    SyncEntryStatus::Identical => report.identical += 1,
                    _ => {}
                }
                report.entries.push(SyncEntry {
                    rel_path: rel.clone(),
                    status,
                    left_size: Some(lm.size),
                    right_size: Some(rm.size),
                    left_modified_secs: lm.modified_secs,
                    right_modified_secs: rm.modified_secs,
                });
            }
        }
    }

    for (rel, rm) in &right_map {
        if !left_map.contains_key(rel) {
            report.only_right += 1;
            report.entries.push(SyncEntry {
                rel_path: rel.clone(),
                status: SyncEntryStatus::OnlyRight,
                left_size: None,
                right_size: Some(rm.size),
                left_modified_secs: None,
                right_modified_secs: rm.modified_secs,
            });
        }
    }

    // Show actionable differences before identical entries.
    report.entries.sort_by(|a, b| {
        let rank = |s: SyncEntryStatus| match s {
            SyncEntryStatus::OnlyLeft => 0,
            SyncEntryStatus::OnlyRight => 1,
            SyncEntryStatus::NewerLeft => 2,
            SyncEntryStatus::NewerRight => 3,
            SyncEntryStatus::SizeDiffers => 4,
            SyncEntryStatus::Identical => 5,
        };
        rank(a.status)
            .cmp(&rank(b.status))
            .then_with(|| a.rel_path.cmp(&b.rel_path))
    });

    Ok(report)
}

fn classify_pair(left: FileMeta, right: FileMeta) -> SyncEntryStatus {
    match (left.modified_secs, right.modified_secs) {
        (Some(ls), Some(rs)) => {
            if ls > rs.saturating_add(MTIME_TOLERANCE_SECS) {
                SyncEntryStatus::NewerLeft
            } else if rs > ls.saturating_add(MTIME_TOLERANCE_SECS) {
                SyncEntryStatus::NewerRight
            } else if left.size != right.size {
                SyncEntryStatus::SizeDiffers
            } else {
                SyncEntryStatus::Identical
            }
        }
        _ => {
            if left.size != right.size {
                SyncEntryStatus::SizeDiffers
            } else {
                SyncEntryStatus::Identical
            }
        }
    }
}

fn copy_file_creating_parents(src: &Path, dst: &Path) -> Result<(), String> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create directory {}: {e}", parent.display()))?;
    }
    fs::copy(src, dst)
        .map(|_| ())
        .map_err(|e| format!("Failed to copy {} -> {}: {e}", src.display(), dst.display()))
}

/// Execute a non-destructive folder sync according to `report` and `direction`.
pub fn execute_sync(
    left: &Path,
    right: &Path,
    report: &FolderDiffReport,
    direction: SyncDirection,
    dry_run: bool,
) -> SyncExecutionSummary {
    let mut summary = SyncExecutionSummary::default();

    for entry in &report.entries {
        let rel = Path::new(&entry.rel_path);
        let left_path = left.join(rel);
        let right_path = right.join(rel);

        let action: Option<(&Path, &Path, bool)> = match (direction, entry.status) {
            (SyncDirection::MirrorLeftToRight, SyncEntryStatus::OnlyLeft) => {
                Some((&left_path, &right_path, false))
            }
            (SyncDirection::MirrorLeftToRight, SyncEntryStatus::NewerLeft | SyncEntryStatus::SizeDiffers) => {
                Some((&left_path, &right_path, true))
            }
            (SyncDirection::MirrorRightToLeft, SyncEntryStatus::OnlyRight) => {
                Some((&right_path, &left_path, false))
            }
            (SyncDirection::MirrorRightToLeft, SyncEntryStatus::NewerRight | SyncEntryStatus::SizeDiffers) => {
                Some((&right_path, &left_path, true))
            }
            (SyncDirection::TwoWayNewest, SyncEntryStatus::OnlyLeft) => {
                Some((&left_path, &right_path, false))
            }
            (SyncDirection::TwoWayNewest, SyncEntryStatus::OnlyRight) => {
                Some((&right_path, &left_path, false))
            }
            (SyncDirection::TwoWayNewest, SyncEntryStatus::NewerLeft) => {
                Some((&left_path, &right_path, true))
            }
            (SyncDirection::TwoWayNewest, SyncEntryStatus::NewerRight) => {
                Some((&right_path, &left_path, true))
            }
            _ => None,
        };

        let Some((src, dst, is_update)) = action else {
            summary.skipped += 1;
            continue;
        };

        if dry_run {
            if is_update {
                summary.updated += 1;
            } else {
                summary.copied += 1;
            }
            continue;
        }

        match copy_file_creating_parents(src, dst) {
            Ok(()) => {
                if is_update {
                    summary.updated += 1;
                } else {
                    summary.copied += 1;
                }
            }
            Err(e) => summary.errors.push(e),
        }
    }

    summary
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    fn unique_temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "files_core_folder_sync_{}_{}_{}",
            tag,
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn test_compare_and_two_way_sync() {
        let base = unique_temp_dir("twoway");
        let left = base.join("left");
        let right = base.join("right");
        fs::create_dir_all(left.join("sub")).unwrap();
        fs::create_dir_all(right.join("sub")).unwrap();

        fs::write(left.join("only_left.txt"), b"L").unwrap();
        fs::write(right.join("only_right.txt"), b"R").unwrap();
        fs::write(left.join("sub/same.txt"), b"same").unwrap();
        fs::write(right.join("sub/same.txt"), b"same").unwrap();

        let report = compare_directories(&left, &right, 1000).unwrap();
        assert_eq!(report.only_left, 1);
        assert_eq!(report.only_right, 1);
        assert_eq!(report.identical, 1);
        assert_eq!(report.total_differences(), 2);

        let summary = execute_sync(&left, &right, &report, SyncDirection::TwoWayNewest, false);
        assert_eq!(summary.copied, 2);
        assert_eq!(summary.updated, 0);
        assert!(summary.errors.is_empty());
        assert!(right.join("only_left.txt").exists());
        assert!(left.join("only_right.txt").exists());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_mirror_left_to_right_respects_direction() {
        let base = unique_temp_dir("mirror");
        let left = base.join("left");
        let right = base.join("right");
        fs::create_dir_all(&left).unwrap();
        fs::create_dir_all(&right).unwrap();

        fs::write(left.join("from_left.txt"), b"hello").unwrap();
        fs::write(right.join("stay_right.txt"), b"world").unwrap();

        let report = compare_directories(&left, &right, 1000).unwrap();
        let summary = execute_sync(&left, &right, &report, SyncDirection::MirrorLeftToRight, false);
        assert_eq!(summary.copied, 1);
        assert!(right.join("from_left.txt").exists());
        assert!(!left.join("stay_right.txt").exists());
        assert!(right.join("stay_right.txt").exists());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_classify_pair_uses_tolerance() {
        let a = FileMeta {
            size: 10,
            modified_secs: Some(100),
        };
        let b = FileMeta {
            size: 10,
            modified_secs: Some(101),
        };
        assert_eq!(classify_pair(a, b), SyncEntryStatus::Identical);

        let c = FileMeta {
            size: 10,
            modified_secs: Some(110),
        };
        assert_eq!(classify_pair(a, c), SyncEntryStatus::NewerRight);
        assert_eq!(classify_pair(c, a), SyncEntryStatus::NewerLeft);

        let _ = Duration::from_secs(1);
    }
}
