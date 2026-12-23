# 02 — Core Engine & Domain Pipeline Specification (`files-rs`)

**Target Modules:** `crates/files-core/src/`, `src/core/`, `src/domain/`, `src/storage/`, `src/app_navigation.rs`, `src/app_state.rs`, `src/app/watchers_scroll.rs`  
**Rust Edition:** `2024` (`tokio = "1.55"`, `rayon = "1.12"`, `walkdir = "3.1.1"`, `lru = "0.19"`, `rusqlite = "0.44"`, `git2 = "0.22.0"`, `notify = "9.0.1"`, `parking_lot = "0.13"`)

---

## 1. Progressive Directory Enumeration & Cooperative Cancellation

### 1.1 Architecture & Invariants
Navigating into a 50,000+ file directory must render the first interactive viewport in `< 16 ms` and enrich metadata, Git statuses, folder sizes, and thumbnails asynchronously without stalling the UI thread or leaking stale background tasks when the user navigates away.

```text
User calls AppWindow::navigate(path, cx) or AppWindow::navigate_pane(pane, path, cx)
  │  (Lexical zero-syscall `ArchiveService::has_archive_ancestor` check on UI thread;
  │   actual `split_archive_path` + `ArchiveService::list_virtual_directory` run off-thread)
  │
  ├─► 0. Stale-While-Revalidate Snapshot Hit (`AppState::dir_snapshot_cache`, 24-dir LRU, <=10k items/dir)
  │      - Immediately paints cached `items`, `folder_background`, and `git_branch` in <0.5 ms
  │        so tab switches to spun-down HDDs never stall the UI thread
  │
  ├─► 1. CancelGuard::reset() ──► atomically sets previous CancelToken = true
  │      - `nav_cancel_guard` (Primary pane) / `nav_cancel_guard_secondary` (Secondary pane)
  │
  ├─► 2. Phase 1 (Background Executor: Single-Pass Listing + Background Tags)
  │      - Reads directory entries using `entry.file_type()`; on Windows (`#[cfg(windows)]`),
  │        `entry.metadata()` reads `WIN32_FIND_DATAW` directly (zero extra syscalls) for all
  │        non-symlink entries, populating `size`, `modified`, `created`, `is_hidden`, `is_system`, `cloud_status`
  │      - Loads `tag_service.get_all_file_tags_map()` on the background thread (zero UI SQLite)
  │      - Checks `cancel_token.is_cancelled()` per entry and surfaces `read_dir` errors via toast
  │      - Updates `dir_snapshot_cache` (if <=10,000 items); skips UI re-sort if snapshot already matches
  │
  ├─► 3. Phase 2 (Background Executor: O(1)-Indexed 2,048-Item Stat Batches)
  │      - Processes only `needs_phase2` entries (symlinks/fallbacks on Windows, all items on Unix)
  │      - Applies batches via `apply_enriched_batch_to_view` (path-verified O(1) `items.get_mut(idx)`
  │        with lazy `HashMap<FilesPath, usize>` fallback if re-sorted while loading)
  │
  ├─► 4. Phase 2.5 (Detached Background Tasks: Single-Pass Git Scan & Optional Folder Sizes)
  │      - Calls `GitService::get_directory_statuses(&git_path)` (opens `git2::Repository` ONCE)
  │      - Extends `target_view.git_status_cache` and updates `dir_snapshot_cache` branch
  │      - When `view.calculate_folder_sizes` is enabled, triggers `folder_size::compute_and_store`
  │
  └─► 5. Phase 3 (Background Executor: Viewport-First Thumbnail & Icon Extraction)
         - Extracts shell icons / thumbnails via persistent `StaThumbnailPool` (`thumbnail_service.rs`)
         - Prioritizes `viewport_item_indices` plus a bounded 48-item trickle fill (without cloning `items`)
         - Writes `(size, mtime)`-keyed PNG files `<stem>_<hash16>_<size_hex>_<mtime_hex>.png` to disk cache
```

### 1.2 `CancelGuard` & `CancelToken` Protocol (`src/core/perf/cancellable_load.rs`)
`AppState` holds both `pub nav_cancel_guard: CancelGuard` (primary pane) and `pub nav_cancel_guard_secondary: CancelGuard` (secondary dual-pane). At the start of navigation:
```rust
let cancel_token = self.state.nav_cancel_guard.reset();
```
Every background closure clones `cancel_token` (`CancelToken` wraps `Arc<AtomicBool>`) and exits early when `cancel_token.is_cancelled()` returns `true` (`Ordering::Acquire`). Recycle Bin background loads also pass `cancel_token` checks.

---

## 2. Single-Pass Git Repository Status Engine (`crates/files-core/src/git_service.rs`)

### 2.1 Why Per-File `Repository::discover` Is Forbidden
Calling `GitService::get_file_status(path)` inside a loop of $N$ files invokes `Repository::discover()` and parses `.git/index` $N$ times. On a 5,000-file repository, that costs `> 1,500 ms` of disk I/O.

### 2.2 Batch API Specification
`GitService::get_directory_statuses(dir_path: &FilesPath) -> HashMap<FilesPath, GitFileStatus>` opens the repository once and queries `repo.statuses(Some(&mut opts))`:
```rust
pub fn get_directory_statuses(
    dir_path: &FilesPath,
) -> std::collections::HashMap<FilesPath, GitFileStatus> {
    let mut map = std::collections::HashMap::new();
    let repo = match Repository::discover(dir_path.as_path()) {
        Ok(r) => r,
        Err(_) => return map,
    };
    if repo.is_bare() {
        return map;
    }
    let workdir = match repo.workdir() {
        Some(w) => w.to_path_buf(),
        None => return map,
    };
    let mut opts = StatusOptions::new();
    opts.include_untracked(true)
        .recurse_untracked_dirs(false)
        .include_ignored(false);
    if let Ok(statuses) = repo.statuses(Some(&mut opts)) {
        for entry in statuses.iter() {
            if let Some(rel_path) = entry.path() {
                // Map git2::Status flags to GitFileStatus and insert normalized workdir.join(rel_path)
            }
        }
    }
    map
}
```

---

## 3. Bounded Thumbnail & Icon Caching Engine

### 3.1 Three-Tier Bounded Cache Architecture
To guarantee active RAM stays `< 80 MB` during standard navigation and `< 120 MB` on 50,000-file directories:

1. **Tier 1 — Raw Bitmap LRU (`src/platform/windows/thumbnail_service.rs`):**
   - Constant: `pub const MAX_RAW_BITMAP_CACHE_ENTRIES: usize = 128;`
   - Worst-case memory: $128 \times (256 \times 256 \times 4\text{ bytes}) = 33,554,432\text{ bytes}$ (**32.0 MB ceiling**).
   - Cross-platform extraction:
     - **Windows (`#[cfg(windows)]`):** Persistent COM STA worker pool (`StaThumbnailPool`) calling `IShellItemImageFactory` (`SIIGBF_BIGGERSIZEOK`) at 256×256 with `SHGetImageList(SHIL_JUMBO)` fallback, `FilterType::Triangle` downscaling in `resize_and_pad`, and `Lanczos3` HICON upscaling.
     - **macOS / Linux (`#[cfg(not(windows))]`):** Decodes images natively via the `image` crate (`image::open` + `FilterType::Lanczos3`) with extension-colored BGRA placeholder fallback.

2. **Tier 2 — Validated PNG Path LRU (`crates/files-core/src/thumbnail_cache.rs`):**
   - Constant: `pub const MAX_CACHE_SIZE: usize = 4_096;`
   - Stores `ThumbnailEntry { png_path: PathBuf, identity: FileIdentity { size, mtime_secs, mtime_nanos }, last_access: SystemTime }`.
   - Disk keys use `sanitize_path(path)` combining up to 48 sanitized filename stem characters with a 16-hex-digit 64-bit `DefaultHasher` hash of the full path (`<stem>_<hash16>.png`), while `AppState`'s `thumbnail_disk_cache_key` appends `<size_hex>_<mtime_hex>.png` so edited files automatically invalidate stale disk PNGs.

3. **Tier 3 — Session Icon Path LRU (`src/app_state.rs`):**
   - Constant: `pub const MAX_ICON_CACHE_ENTRIES: usize = 8_192;`
   - `AppState::icon_cache: Arc<Mutex<lru::LruCache<FilesPath, PathBuf>>>` bounds extracted icon PNG path lookups over long sessions (alongside `tab_thumbnail_cache` capped at `256` entries).

---

## 4. File System Watcher (`src/app/watchers_scroll.rs` & `crates/files-core/src/debounced_file_watcher.rs`)

- **Current Implementation (`src/app/watchers_scroll.rs:start_file_watcher_for`):** Spawns a `notify::RecommendedWatcher` (`ReadDirectoryChangesW` on Windows, `FSEvents` on macOS, `inotify` on Linux) sending `FileEvent` messages (`Created`, `Removed`, `Modified`, `Renamed`) over an `mpsc` channel, drained non-blockingly each frame in `AppWindow::poll_file_events(cx)`.
- **Debouncer Module (`crates/files-core/src/debounced_file_watcher.rs`):** `DebouncedFileWatcher::new(debounce_duration: Duration)` implements configurable quiet-window event coalescing and is unit-tested, **remaining unwired** from `AppWindow::start_file_watcher_for` (tracked as a follow-up integration task in `docs/tasks/HERMES_EXECUTION_PLAN.md` so large `cargo build` / `npm install` bursts inside an open directory coalesce over a bounded window such as `50 ms` quiet / `250 ms` max wait).
