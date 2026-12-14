//! Directory enumeration benchmarks.
//! Provides helper functions to measure directory listing performance
//! and compare against baseline expectations.

use std::path::Path;
use std::time::{Duration, Instant};

/// Result of a directory listing benchmark.
#[derive(Debug, Clone)]
pub struct BenchResult {
    pub method: &'static str,
    pub path: String,
    pub file_count: usize,
    pub duration: Duration,
    pub files_per_second: f64,
}

impl BenchResult {
    pub fn new(method: &'static str, path: &Path, file_count: usize, duration: Duration) -> Self {
        let secs = duration.as_secs_f64();
        let fps = if secs > 0.0 {
            file_count as f64 / secs
        } else {
            0.0
        };
        Self {
            method,
            path: path.to_string_lossy().into_owned(),
            file_count,
            duration,
            files_per_second: fps,
        }
    }
}

/// Time how long it takes to enumerate a directory using walkdir (depth 1).
pub fn bench_jwalk(path: &Path) -> Result<BenchResult, String> {
    if !path.exists() {
        return Err(format!("Path does not exist: {}", path.display()));
    }
    let start = Instant::now();
    let mut count = 0;
    for entry in walkdir::WalkDir::new(path).min_depth(1).max_depth(1) {
        match entry {
            Ok(_) => count += 1,
            Err(e) => return Err(e.to_string()),
        }
    }
    let duration = start.elapsed();
    Ok(BenchResult::new("walkdir", path, count, duration))
}

/// Time how long it takes to enumerate a directory using std::fs::read_dir.
pub fn bench_std_fs(path: &Path) -> Result<BenchResult, String> {
    let start = Instant::now();
    let mut count = 0;
    let entries = std::fs::read_dir(path).map_err(|e| e.to_string())?;
    for entry in entries {
        if entry.is_ok() {
            count += 1;
        }
    }
    let duration = start.elapsed();
    Ok(BenchResult::new("std::fs", path, count, duration))
}

/// Run both benchmarks and return comparison.
pub fn compare_methods(path: &Path) -> Result<(BenchResult, BenchResult), String> {
    let jwalk_result = bench_jwalk(path)?;
    let std_result = bench_std_fs(path)?;
    Ok((jwalk_result, std_result))
}

/// Print a formatted benchmark comparison.
pub fn print_comparison(jwalk: &BenchResult, std_fs: &BenchResult) {
    println!("Directory enumeration comparison:");
    println!("  Path: {}", jwalk.path);
    println!("  Files: {}", jwalk.file_count);
    println!("  Method   | Duration    | Files/sec");
    println!("  ---------+-------------+----------");
    println!(
        "  jwalk    | {:>10.3}s | {:>8.1}",
        jwalk.duration.as_secs_f64(),
        jwalk.files_per_second
    );
    println!(
        "  std::fs  | {:>10.3}s | {:>8.1}",
        std_fs.duration.as_secs_f64(),
        std_fs.files_per_second
    );
    if std_fs.duration.as_secs_f64() > 0.0 {
        let ratio = jwalk.duration.as_secs_f64() / std_fs.duration.as_secs_f64();
        println!(
            "  Ratio: jwalk is {:.2}x {}",
            ratio,
            if ratio > 1.0 { "slower" } else { "faster" }
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_bench_empty_dir() {
        let tmp = TempDir::new().unwrap();
        let result = bench_jwalk(tmp.path()).unwrap();
        assert_eq!(result.method, "walkdir");
        let _ = result.file_count;
        assert!(result.duration.as_secs_f64() >= 0.0);
    }

    #[test]
    fn test_bench_std_fs_empty() {
        let tmp = TempDir::new().unwrap();
        let result = bench_std_fs(tmp.path()).unwrap();
        assert_eq!(result.method, "std::fs");
    }

    #[test]
    fn test_bench_non_existent_path() {
        let result = bench_jwalk(Path::new("/nonexistent_path_xyz"));
        assert!(result.is_err());
    }

    #[test]
    fn test_compare_methods() {
        let tmp = TempDir::new().unwrap();
        for i in 0..5 {
            std::fs::write(tmp.path().join(format!("f{}.txt", i)), "data").unwrap();
        }
        let (jwalk_res, std_res) = compare_methods(tmp.path()).unwrap();
        assert_eq!(jwalk_res.file_count, 5);
        assert_eq!(std_res.file_count, 5);
    }

    #[test]
    fn test_bench_result_formatting() {
        let result = BenchResult::new("test", Path::new("/tmp"), 100, Duration::from_millis(500));
        assert!(result.files_per_second > 0.0);
        assert_eq!(result.file_count, 100);
        assert_eq!(result.method, "test");
    }

    #[test]
    fn test_print_comparison_no_panic() {
        let j = BenchResult::new("jwalk", Path::new("/tmp"), 100, Duration::from_millis(200));
        let s = BenchResult::new(
            "std::fs",
            Path::new("/tmp"),
            100,
            Duration::from_millis(300),
        );
        // Just verify no panic
        print_comparison(&j, &s);
    }

    #[test]
    fn test_bench_result_zero_duration() {
        let result = BenchResult::new("zero", Path::new("/"), 0, Duration::ZERO);
        assert_eq!(result.files_per_second, 0.0);
    }

    #[test]
    fn test_archive_has_archive_ancestor_zero_syscall() {
        use crate::storage::archive_service::ArchiveService;
        assert!(!ArchiveService::has_archive_ancestor(Path::new(
            r"D:\HDD_Media\Projects\2026\Footage"
        )));
        assert!(ArchiveService::has_archive_ancestor(Path::new(
            r"D:\Downloads\release.zip"
        )));
        assert!(ArchiveService::has_archive_ancestor(Path::new(
            r"D:\Downloads\release.zip\inner\dir"
        )));
        assert!(ArchiveService::has_archive_ancestor(Path::new(
            "/tmp/archive.tar.gz/src"
        )));
    }

    #[test]
    fn test_dir_snapshot_cache_lru_bounding() {
        use crate::app_state::{CachedDirSnapshot, MAX_DIR_SNAPSHOT_CACHE_ENTRIES};
        use crate::core::path_util::FilesPath;
        use std::num::NonZeroUsize;

        let mut cache = lru::LruCache::new(
            NonZeroUsize::new(MAX_DIR_SNAPSHOT_CACHE_ENTRIES).unwrap(),
        );
        for i in 0..(MAX_DIR_SNAPSHOT_CACHE_ENTRIES + 10) {
            let p = FilesPath::new(format!(r"D:\folder_{}", i));
            cache.put(
                p,
                CachedDirSnapshot {
                    items: Vec::new(),
                    folder_background: Default::default(),
                    git_branch: None,
                },
            );
        }
        assert_eq!(cache.len(), MAX_DIR_SNAPSHOT_CACHE_ENTRIES);
        assert!(cache.get(&FilesPath::new(r"D:\folder_0")).is_none());
        assert!(
            cache
                .get(&FilesPath::new(format!(
                    r"D:\folder_{}",
                    MAX_DIR_SNAPSHOT_CACHE_ENTRIES + 9
                )))
                .is_some()
        );
    }

    #[test]
    fn test_item_tags_fast_path_and_populated() {
        use crate::core::path_util::FilesPath;
        use crate::domain::metadata::FileItem;
        use crate::storage::storage::FileType;
        use crate::ui::views::main_view::MainViewState;
        use crate::config::config::ViewMode;

        let mut state = MainViewState::new(FilesPath::new(r"D:\test"), ViewMode::Details);
        let item = FileItem {
            name: "doc.txt".to_string(),
            path: FilesPath::new(r"D:\test\doc.txt"),
            file_type: FileType::File,
            size: 128,
            is_hidden: false,
            is_system: false,
            modified: None,
            created: None,
            tags: Vec::new(),
            cloud_status: Default::default(),
        };
        assert!(state.item_tags(&item).is_none());

        state
            .tags_cache
            .insert(r"D:\test\doc.txt".to_string(), vec!["Important".to_string()]);
        assert_eq!(
            state.item_tags(&item).map(|s| s.to_vec()),
            Some(vec!["Important".to_string()])
        );
    }

    fn make_bench_items(count: usize) -> Vec<crate::domain::metadata::FileItem> {
        use crate::core::path_util::FilesPath;
        use crate::domain::metadata::FileItem;
        use crate::storage::storage::FileType;
        use std::time::{Duration, UNIX_EPOCH};

        let exts = ["rs", "md", "json", "png", "txt", "mp4", "pdf", "zip"];
        let base_time = UNIX_EPOCH + Duration::from_secs(1_760_000_000);
        (0..count)
            .map(|i| {
                let is_dir = i % 10 == 0;
                let name = if is_dir {
                    format!("folder_{:05}", i)
                } else {
                    format!("file_{:05}.{}", i, exts[i % exts.len()])
                };
                FileItem {
                    path: FilesPath::new(format!(r"D:\bench\{}", name)),
                    name,
                    file_type: if is_dir {
                        FileType::Directory
                    } else {
                        FileType::File
                    },
                    size: ((i as u64) * 1024) % (50 * 1024 * 1024),
                    is_hidden: false,
                    is_system: false,
                    modified: Some(base_time + Duration::from_secs((i as u64) * 60)),
                    created: Some(base_time),
                    tags: Vec::new(),
                    cloud_status: Default::default(),
                }
            })
            .collect()
    }

    #[test]
    fn bench_all_categories() {
        use crate::app_state::{icon_paths_for_dir, MAX_ICON_CACHE_ENTRIES};
        use crate::config::config::{GroupColumn, SortBy, ViewMode};
        use crate::core::path_util::FilesPath;
        use crate::domain::git_service::GitService;
        use crate::domain::thumbnail_cache::ThumbnailCache;
        use crate::storage::archive_service::ArchiveService;
        use crate::storage::folder_size::peek_cached_size;
        use crate::ui::components::bouncy_scroll::BouncyScrollState;
        use crate::ui::views::helpers::{
            adaptive_three_line_label, format_size, format_system_time, natural_cmp,
        };
        use crate::ui::views::main_view::MainViewState;
        use std::hint::black_box;
        use std::num::NonZeroUsize;
        use std::path::PathBuf;
        use std::time::UNIX_EPOCH;

        println!("\n=== files-rs Multi-Category Performance Benchmark ===");

        // 1. Archive Path Detection (Tab-Switch UI Hot Path)
        let normal_path = Path::new(r"D:\HDD_Media\Projects\2026\Footage\Clip_01");
        let t0 = Instant::now();
        for _ in 0..100_000 {
            black_box(ArchiveService::split_archive_path(black_box(normal_path)));
        }
        let d_arch = t0.elapsed();
        println!(
            "[1] Archive Path Check (100k normal paths): {:.3} ms ({:.1} ns/op)",
            d_arch.as_secs_f64() * 1000.0,
            d_arch.as_nanos() as f64 / 100_000.0
        );

        // 2. Directory Enumeration (1,000 & 10,000 files)
        for &n in &[1_000usize, 10_000usize] {
            let tmp = TempDir::new().unwrap();
            for i in 0..n {
                std::fs::write(tmp.path().join(format!("item_{:05}.txt", i)), b"bench").unwrap();
            }
            let t_single = Instant::now();
            let mut single_count = 0usize;
            if let Ok(rd) = std::fs::read_dir(tmp.path()) {
                for entry in rd.flatten() {
                    let _ft = entry.file_type().ok();
                    let _md = entry.metadata().ok();
                    single_count += 1;
                }
            }
            let d_single = t_single.elapsed();

            let t_two = Instant::now();
            let mut two_count = 0usize;
            let mut paths = Vec::with_capacity(n);
            if let Ok(rd) = std::fs::read_dir(tmp.path()) {
                for entry in rd.flatten() {
                    let _ft = entry.file_type().ok();
                    paths.push(entry.path());
                    two_count += 1;
                }
            }
            for p in &paths {
                let _md = std::fs::metadata(p).ok();
            }
            let d_two = t_two.elapsed();
            let speedup = d_two.as_secs_f64() / d_single.as_secs_f64().max(1e-9);
            println!(
                "[2] Dir Enum ({} files): single-pass {:.2} ms ({:.0} files/s) vs two-pass {:.2} ms ({:.2}x speedup)",
                single_count.max(two_count),
                d_single.as_secs_f64() * 1000.0,
                n as f64 / d_single.as_secs_f64().max(1e-9),
                d_two.as_secs_f64() * 1000.0,
                speedup
            );
        }

        // 3. Sorting & Filtering (10k & 50k items)
        for &n in &[10_000usize, 50_000usize] {
            let mut state = MainViewState::new(FilesPath::new(r"D:\bench"), ViewMode::Details);
            state.items = make_bench_items(n);

            for (label, col) in [
                ("Name", SortBy::Name),
                ("Size", SortBy::Size),
                ("DateModified", SortBy::DateModified),
            ] {
                state.sort.column = col;
                state.bump_items_revision();
                let t = Instant::now();
                let rc = state.visible_items_rc();
                let d = t.elapsed();
                black_box(rc.len());
                println!(
                    "[3] Sort {} ({} items): {:.2} ms",
                    label,
                    n,
                    d.as_secs_f64() * 1000.0
                );
            }

            state.filter_text = "99".to_string();
            state.bump_items_revision();
            let t_filt = Instant::now();
            let rc_f = state.visible_items_rc();
            let d_filt = t_filt.elapsed();
            println!(
                "[3] Substring Filter ({} -> {} items): {:.2} ms",
                n,
                rc_f.len(),
                d_filt.as_secs_f64() * 1000.0
            );

            let t_hit = Instant::now();
            for _ in 0..10_000 {
                black_box(state.visible_items_rc());
            }
            let d_hit = t_hit.elapsed();
            println!(
                "[3] visible_items_rc() cache-hit ({} items, 10k calls): {:.2} ms ({:.0} ns/call)",
                n,
                d_hit.as_secs_f64() * 1000.0,
                d_hit.as_nanos() as f64 / 10_000.0
            );
        }

        // 4. Grouped View Building (10k items)
        {
            let mut state = MainViewState::new(FilesPath::new(r"D:\bench"), ViewMode::Details);
            state.items = make_bench_items(10_000);
            let visible = state.visible_items_rc();
            for (label, grp) in [
                ("Name", GroupColumn::Name),
                ("DateModified", GroupColumn::DateModified),
                ("Size", GroupColumn::Size),
                ("FileType", GroupColumn::FileType),
            ] {
                state.group_by = grp;
                let t = Instant::now();
                let mut groups: std::collections::BTreeMap<(i64, String), usize> =
                    std::collections::BTreeMap::new();
                for &idx in visible.iter() {
                    if let Some(key) = state.get_group_key_and_rank(&state.items[idx]) {
                        *groups.entry(key).or_insert(0) += 1;
                    }
                }
                let d = t.elapsed();
                println!(
                    "[4] Group By {} (10k items -> {} groups): {:.2} ms",
                    label,
                    groups.len(),
                    d.as_secs_f64() * 1000.0
                );
            }
        }

        // 5. Render Hot-Path Micro-Ops (50k iterations)
        {
            let items = make_bench_items(50_000);
            let mut state = MainViewState::new(FilesPath::new(r"D:\bench"), ViewMode::Grid);
            state.show_extensions = false;

            let t_cmp = Instant::now();
            for i in 0..49_999 {
                black_box(natural_cmp(&items[i].name, &items[i + 1].name));
            }
            println!(
                "[5] natural_cmp (50k): {:.2} ms",
                t_cmp.elapsed().as_secs_f64() * 1000.0
            );

            let t_dt = Instant::now();
            for it in &items {
                black_box(format_system_time(it.modified));
            }
            println!(
                "[5] format_system_time (50k): {:.2} ms",
                t_dt.elapsed().as_secs_f64() * 1000.0
            );

            let t_sz = Instant::now();
            for it in &items {
                black_box(format_size(it.size));
            }
            println!(
                "[5] format_size (50k): {:.2} ms",
                t_sz.elapsed().as_secs_f64() * 1000.0
            );

            let t_tags_empty = Instant::now();
            for it in &items {
                black_box(state.item_tags(it));
            }
            println!(
                "[5] item_tags empty-cache (50k): {:.2} ms",
                t_tags_empty.elapsed().as_secs_f64() * 1000.0
            );

            state
                .tags_cache
                .insert(r"D:\bench\file_00001.md".to_string(), vec!["Work".to_string()]);
            let t_tags_pop = Instant::now();
            for it in &items {
                black_box(state.item_tags(it));
            }
            println!(
                "[5] item_tags populated-cache (50k): {:.2} ms",
                t_tags_pop.elapsed().as_secs_f64() * 1000.0
            );

            let t_disp = Instant::now();
            for it in &items {
                black_box(state.display_name(it));
            }
            println!(
                "[5] display_name zero-alloc (50k): {:.2} ms",
                t_disp.elapsed().as_secs_f64() * 1000.0
            );

            let t_lbl = Instant::now();
            for it in &items {
                black_box(adaptive_three_line_label(&it.name, 140.0, 13.0, 10.0));
            }
            println!(
                "[5] adaptive_three_line_label (50k): {:.2} ms",
                t_lbl.elapsed().as_secs_f64() * 1000.0
            );
        }

        // 6. Caches & Lookups
        {
            let tc = ThumbnailCache::with_capacity(4_096);
            let t_tc = Instant::now();
            for i in 0..10_000 {
                let p = FilesPath::new(format!(r"D:\bench\file_{}.png", i));
                tc.insert(&p, PathBuf::from(format!(r"C:\temp\{}.png", i)));
                black_box(tc.get(&p));
            }
            println!(
                "[6] ThumbnailCache 10k insert+get (LRU 4096): {:.2} ms",
                t_tc.elapsed().as_secs_f64() * 1000.0
            );

            let mut lru_icons = lru::LruCache::new(
                NonZeroUsize::new(MAX_ICON_CACHE_ENTRIES).unwrap(),
            );
            for i in 0..MAX_ICON_CACHE_ENTRIES {
                let dir = if i < 200 { r"D:\active" } else { r"D:\other" };
                lru_icons.put(
                    FilesPath::new(format!(r"{}\item_{}.txt", dir, i)),
                    PathBuf::from(format!(r"C:\temp\icon_{}.png", i)),
                );
            }
            let t_ic = Instant::now();
            let active_map = icon_paths_for_dir(&lru_icons, Path::new(r"D:\active"));
            println!(
                "[6] icon_paths_for_dir (8192 LRU -> {} matches): {:.3} ms",
                active_map.len(),
                t_ic.elapsed().as_secs_f64() * 1000.0
            );

            let probe = Path::new(r"D:\nonexistent_folder_bench");
            let t_fsz = Instant::now();
            for _ in 0..10_000 {
                black_box(peek_cached_size(probe));
            }
            println!(
                "[6] FolderSizeService::peek_cached_size (10k misses): {:.2} ms",
                t_fsz.elapsed().as_secs_f64() * 1000.0
            );
        }

        // 7. Scroll & Spring Physics (10,000 frames @ 144 Hz)
        {
            let mut scroll = BouncyScrollState::new();
            scroll.update_bounds(50_000.0, 800.0);
            scroll.apply_scroll_delta(-1200.0);
            let dt = 1.0 / 144.0;
            let t_scr = Instant::now();
            for _ in 0..10_000 {
                black_box(scroll.tick_spring(dt));
            }
            let d_scr = t_scr.elapsed();
            println!(
                "[7] BouncyScrollState::tick_spring (10k frames @ 144Hz): {:.3} ms ({:.1} ns/frame)",
                d_scr.as_secs_f64() * 1000.0,
                d_scr.as_nanos() as f64 / 10_000.0
            );
        }

        // 8. Git Status Single-Pass on Repo
        {
            let repo_path = FilesPath::new(env!("CARGO_MANIFEST_DIR"));
            let t_git = Instant::now();
            let statuses = GitService::get_directory_statuses(&repo_path);
            println!(
                "[8] GitService::get_directory_statuses ({} entries): {:.2} ms",
                statuses.len(),
                t_git.elapsed().as_secs_f64() * 1000.0
            );
        }

        let _ = UNIX_EPOCH;
    }
}
