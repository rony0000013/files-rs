use crate::core::path_util::FilesPath;
use anyhow::Result;
use parking_lot::{Mutex, RwLock};
use rustc_hash::{FxHashMap, FxHashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

pub struct FolderSizeService;

impl FolderSizeService {
    /// Recursively calculates the total size of a folder asynchronously.
    pub async fn calculate_size(path: &FilesPath) -> Result<u64> {
        let path_buf = path.as_path().to_path_buf();
        if let Some(cached) = peek_cached_size(&path_buf) {
            return Ok(cached);
        }
        let computed = tokio::task::spawn_blocking(move || compute_and_store(&path_buf)).await?;
        Ok(computed)
    }
}

// ─── Persistent Hashed Folder-Size Cache & Incremental Drive Indexer ─────────
//
// Architecture:
// 1. `SIZE_CACHE`: Global `RwLock<HashMap<PathBuf, CacheEntry>>` storing `(mtime_hash, size, dirty)`
//    for every computed directory AND all of its subdirectories (populated bottom-up).
// 2. `peek_cached_size(dir)`: Zero-syscall, non-blocking (`try_read`) O(1) lookup safe for
//    60-240 FPS UI `render()` frames and live rubber-band lasso selection.
// 3. `cached_size(dir)`: Fast lookup that checks the in-memory hashed entry and validates
//    the lightweight directory `mtime_hash` (single metadata stat, NEVER `read_dir().count()`).
// 4. `compute_and_store(dir)`: Deduplicated parallel Rayon walk (`walk_parallel_bottom_up`)
//    that reuses unchanged cached subtrees and batch-inserts sizes for all visited subfolders.
// 5. `invalidate_path_and_ancestors(path)`: Called by the file watcher and file operations
//    (copy/move/delete/rename/new folder) so only the modified folder branch is recomputed.
// 6. `index_all_drives_background(roots, force_full)`: Background drive-wide indexer that
//    scans all local drives once, persists the hashed index to disk, and thereafter only
//    updates folders whose `mtime_hash` changed.

#[derive(Clone, Copy, Debug)]
struct CacheEntry {
    /// Lightweight hash derived from directory modification time (`mtime`).
    sig: u64,
    /// Total recursive bytes of all files inside this directory.
    size: u64,
    /// Marked true when a file-system event or file operation modified a descendant.
    dirty: bool,
}

static CACHED_FOLDER_COUNT: AtomicUsize = AtomicUsize::new(0);
static DRIVE_INDEXING_ACTIVE: AtomicBool = AtomicBool::new(false);
static PERSISTENT_CACHE_LOADED: AtomicBool = AtomicBool::new(false);
static LAST_PERSIST_EPOCH_SECS: AtomicU64 = AtomicU64::new(0);

fn size_cache() -> &'static RwLock<FxHashMap<PathBuf, CacheEntry>> {
    static CACHE: OnceLock<RwLock<FxHashMap<PathBuf, CacheEntry>>> = OnceLock::new();
    CACHE.get_or_init(|| RwLock::new(FxHashMap::with_capacity_and_hasher(16_384, Default::default())))
}

fn in_flight_dirs() -> &'static Mutex<FxHashSet<PathBuf>> {
    static IN_FLIGHT: OnceLock<Mutex<FxHashSet<PathBuf>>> = OnceLock::new();
    IN_FLIGHT.get_or_init(|| Mutex::new(FxHashSet::default()))
}

/// Normalize a path key so trailing-slash or case differences on Windows don't miss cache.
#[inline]
fn normalize_key(dir: &Path) -> PathBuf {
    let mut s = dir.to_string_lossy().into_owned();
    while (s.ends_with('\\') || s.ends_with('/')) && s.len() > 1 {
        if cfg!(windows) && s.len() == 3 && s.as_bytes()[1] == b':' {
            break;
        }
        s.pop();
    }
    if cfg!(windows) {
        s.make_ascii_lowercase();
    }
    PathBuf::from(s)
}

/// Compute a fast single-stat metadata signature (`mtime` in seconds/nanos) without
/// iterating directory entries (`read_dir().count()`).
#[inline]
fn fast_dir_signature(dir: &Path) -> Option<u64> {
    let md = std::fs::metadata(dir).ok()?;
    let mtime_ns = md
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    Some(mtime_ns.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ md.len())
}

/// Zero-syscall, non-blocking O(1) lookup for UI rendering, status bar, and live lasso selection.
/// Never touches the disk and never blocks the UI thread if a background writer holds the lock.
#[inline]
pub fn peek_cached_size(dir: &Path) -> Option<u64> {
    let key = normalize_key(dir);
    let guard = size_cache().try_read()?;
    guard.get(&key).filter(|e| !e.dirty).map(|e| e.size)
}

/// Fast cached folder size lookup. Checks the in-memory hashed cache first without blocking
/// directory enumeration. If an entry exists and is not marked dirty, returns its cached size.
pub fn cached_size(dir: &Path) -> Option<u64> {
    let key = normalize_key(dir);
    if let Some(guard) = size_cache().try_read()
        && let Some(entry) = guard.get(&key)
        && !entry.dirty
    {
        return Some(entry.size);
    }
    None
}

/// Insert or update a computed folder size in the in-memory hashed cache.
pub fn store_cached_size(dir: &Path, size: u64) {
    let key = normalize_key(dir);
    let sig = fast_dir_signature(dir).unwrap_or(0);
    let mut guard = size_cache().write();
    guard.insert(
        key,
        CacheEntry {
            sig,
            size,
            dirty: false,
        },
    );
    CACHED_FOLDER_COUNT.store(guard.len(), Ordering::Relaxed);
}

/// Returns the number of folders currently stored in the hashed size cache.
#[inline]
pub fn cached_folder_count() -> usize {
    CACHED_FOLDER_COUNT.load(Ordering::Relaxed)
}

/// Returns `true` while the background all-drives folder size indexer is running.
#[inline]
pub fn is_drive_indexing() -> bool {
    DRIVE_INDEXING_ACTIVE.load(Ordering::Relaxed)
}

/// Clear all in-memory and persisted folder size cache entries.
pub fn clear_cache() {
    {
        let mut guard = size_cache().write();
        guard.clear();
        CACHED_FOLDER_COUNT.store(0, Ordering::Relaxed);
    }
    let cache_file = persistent_cache_file_path();
    let _ = std::fs::remove_file(cache_file);
}

/// Mark `changed_path` and every ancestor directory up to the drive root as dirty so that
/// only the modified branch is recomputed on next access or background refresh.
pub fn invalidate_path_and_ancestors(changed_path: &Path) {
    let mut guard = size_cache().write();
    let mut cur = Some(changed_path);
    while let Some(p) = cur {
        let key = normalize_key(p);
        if let Some(entry) = guard.get_mut(&key) {
            entry.dirty = true;
        }
        cur = p.parent();
    }
}

/// Invalidate `changed_path` and its ancestor chain, then asynchronously recompute
/// `changed_path` (if it is a directory) and its parent directory on a background thread.
pub fn refresh_changed_branch_background(changed_path: PathBuf) {
    invalidate_path_and_ancestors(&changed_path);
    std::thread::spawn(move || {
        let target_dir = if changed_path.is_dir() {
            Some(changed_path)
        } else {
            changed_path.parent().map(|p| p.to_path_buf())
        };
        if let Some(dir) = target_dir {
            let _ = compute_and_store(&dir);
        }
    });
}

/// Blocking dust-style parallel recursive walk with bottom-up subtree caching and in-flight
/// deduplication. Call from a background thread, never from `render()`.
pub fn compute_and_store(dir: &Path) -> u64 {
    compute_and_store_cancellable(dir, None).unwrap_or(0)
}

/// Cancellable variant of [`compute_and_store`] that aborts early without caching partial
/// totals when `cancel` fires.
pub fn compute_and_store_cancellable(
    dir: &Path,
    cancel: Option<&dyn Fn() -> bool>,
) -> Option<u64> {
    if cancel.is_some_and(|c| c()) {
        return None;
    }
    ensure_persistent_cache_loaded();

    let key = normalize_key(dir);
    // Fast path: if already cached, clean, and signature matches non-zero, return immediately.
    let current_sig = fast_dir_signature(dir).unwrap_or(0);
    {
        let guard = size_cache().read();
        if let Some(entry) = guard.get(&key)
            && !entry.dirty
            && current_sig != 0
            && entry.sig == current_sig
        {
            return Some(entry.size);
        }
    }
    if cancel.is_some_and(|c| c()) {
        return None;
    }
    // Deduplicate concurrent walks of the exact same directory.
    struct InFlightGuard(PathBuf);
    impl Drop for InFlightGuard {
        fn drop(&mut self) {
            in_flight_dirs().lock().remove(&self.0);
        }
    }
    let _in_flight_guard = {
        let acquired = in_flight_dirs().lock().insert(key.clone());
        if !acquired {
            std::thread::sleep(std::time::Duration::from_millis(25));
            if let Some(sz) = peek_cached_size(dir) {
                return Some(sz);
            }
            None
        } else {
            Some(InFlightGuard(key.clone()))
        }
    };

    let sequential = crate::platform::drives::is_rotational_drive(dir);
    let collected = Mutex::new(Vec::<(PathBuf, CacheEntry)>::with_capacity(256));
    let total = walk_parallel_bottom_up(dir, 0, false, sequential, &collected, None);
    if cancel.is_some_and(|c| c()) {
        return None;
    }

    // Batch-insert all discovered subfolder sizes + root size in a single write lock.
    {
        let mut guard = size_cache().write();
        for (p, entry) in collected.into_inner() {
            guard.insert(p, entry);
        }
        guard.insert(
            key.clone(),
            CacheEntry {
                sig: current_sig,
                size: total,
                dirty: false,
            },
        );
        const MAX_SIZE_CACHE_ENTRIES: usize = 200_000;
        if guard.len() > MAX_SIZE_CACHE_ENTRIES {
            let excess = guard.len() - MAX_SIZE_CACHE_ENTRIES;
            let mut by_depth: Vec<(usize, PathBuf)> = guard
                .keys()
                .map(|k| (path_depth(k), k.clone()))
                .collect();
            by_depth.sort_unstable_by_key(|a| std::cmp::Reverse(a.0));
            for (_, k) in by_depth.into_iter().take(excess) {
                guard.remove(&k);
            }
        }
        CACHED_FOLDER_COUNT.store(guard.len(), Ordering::Relaxed);
    }

    maybe_persist_cache_throttled();
    Some(total)
}

/// Bounded worker pool for folder-size walks.
///
/// Rayon's 16-thread global pool turns one recursive walk into ~16 simultaneous random-read
/// streams, which pegs a spinning USB drive (96% active, 30+ ms response) and stalls every
/// other tab on it. A single bounded pool keeps useful parallelism on SSDs and stays gentle
/// on spinning media.
fn bounded_size_pool() -> Option<&'static rayon::ThreadPool> {
    static POOL: OnceLock<Option<rayon::ThreadPool>> = OnceLock::new();
    POOL.get_or_init(|| {
        rayon::ThreadPoolBuilder::new()
            .num_threads(4)
            .thread_name(|i| format!("folder-size-{i}"))
            .build()
            .ok()
    })
    .as_ref()
}

#[inline]
fn path_depth(p: &Path) -> usize {
    p.components().count()
}

fn truncate_snapshot_by_depth(entries: &mut Vec<(PathBuf, u64, u64)>, max_entries: usize) {
    if entries.len() > max_entries && max_entries > 0 {
        entries.select_nth_unstable_by_key(max_entries, |(p, _, _)| path_depth(p));
        entries.truncate(max_entries);
    }
}

/// Cross-platform helper returning used bytes on the volume containing `root` (0 on non-Windows).
fn drive_used_bytes(root: &Path) -> u64 {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

        let wide: Vec<u16> = root
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut free_available = 0u64;
        let mut total_bytes = 0u64;
        let mut total_free = 0u64;
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                PCWSTR(wide.as_ptr()),
                Some(&mut free_available),
                Some(&mut total_bytes),
                Some(&mut total_free),
            )
        };
        if ok.is_ok() {
            total_bytes.saturating_sub(total_free)
        } else {
            0
        }
    }
    #[cfg(not(windows))]
    {
        let _ = root;
        0
    }
}

/// Throttled, lock-free progress reporter for background drive folder-size indexing.
struct WalkProgressReporter {
    bytes_scanned: AtomicU64,
    folders_scanned: AtomicU64,
    total_bytes_estimate: u64,
    last_report_ms: AtomicU64,
    start: std::time::Instant,
    engine: std::sync::Arc<crate::core::progress::ProgressEngine>,
    job_id: uuid::Uuid,
    cancel: std::sync::Arc<AtomicBool>,
    pause: std::sync::Arc<AtomicBool>,
}

impl WalkProgressReporter {
    fn new(
        total_bytes_estimate: u64,
        engine: std::sync::Arc<crate::core::progress::ProgressEngine>,
        job_id: uuid::Uuid,
    ) -> Self {
        let cancel = engine.cancel_flag(job_id);
        let pause = engine.pause_flag(job_id);
        Self {
            bytes_scanned: AtomicU64::new(0),
            folders_scanned: AtomicU64::new(0),
            total_bytes_estimate,
            last_report_ms: AtomicU64::new(0),
            start: std::time::Instant::now(),
            engine,
            job_id,
            cancel,
            pause,
        }
    }

    #[inline]
    fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    #[inline]
    fn wait_if_paused(&self) -> bool {
        while self.pause.load(Ordering::Relaxed) {
            if self.is_cancelled() {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
        self.is_cancelled()
    }

    #[inline]
    fn record_file_bytes(&self, bytes: u64) {
        if bytes > 0 {
            self.bytes_scanned.fetch_add(bytes, Ordering::Relaxed);
        }
    }

    fn record_folder(&self, path: &Path) {
        let folders = self.folders_scanned.fetch_add(1, Ordering::Relaxed) + 1;
        let elapsed_ms = self.start.elapsed().as_millis() as u64;
        let prev = self.last_report_ms.load(Ordering::Relaxed);
        if elapsed_ms.saturating_sub(prev) < 150 {
            return;
        }
        if self
            .last_report_ms
            .compare_exchange(prev, elapsed_ms, Ordering::Relaxed, Ordering::Relaxed)
            .is_err()
        {
            return;
        }
        let bytes = self.bytes_scanned.load(Ordering::Relaxed);
        let total_est = if self.total_bytes_estimate > 0 {
            self.total_bytes_estimate.max(bytes.saturating_add(1))
        } else {
            0
        };
        let label = path.to_string_lossy().into_owned();
        let rt = crate::core::transfer::io_handle();
        rt.block_on(self.engine.report_with_items(
            self.job_id,
            if total_est > 0 { bytes.min(total_est) } else { bytes },
            total_est,
            folders,
            0,
            &label,
        ));
    }

    fn report_final(&self) {
        let bytes = self.bytes_scanned.load(Ordering::Relaxed);
        let folders = self.folders_scanned.load(Ordering::Relaxed);
        let total = self.total_bytes_estimate.max(bytes);
        let rt = crate::core::transfer::io_handle();
        rt.block_on(self.engine.report_with_items(
            self.job_id,
            total,
            total,
            folders,
            0,
            "Finishing index...",
        ));
    }
}

/// Parallel (or sequential on rotational HDDs) recursive directory walk that:
/// 1. Reuses clean cached subtree sizes whose `fast_dir_signature` has not changed (when `!force_full`).
/// 2. Records the computed `(PathBuf, CacheEntry)` for every visited subdirectory so selecting any
///    subfolder later is an instant O(1) memory hit.
fn walk_parallel_bottom_up(
    dir: &Path,
    depth: u32,
    force_full: bool,
    sequential: bool,
    collected: &Mutex<Vec<(PathBuf, CacheEntry)>>,
    progress: Option<&WalkProgressReporter>,
) -> u64 {
    use rayon::prelude::*;
    if depth > 64 {
        return 0;
    }
    if let Some(p) = progress
        && p.wait_if_paused()
    {
        return 0;
    }

    let norm_dir = normalize_key(dir);
    let dir_sig = fast_dir_signature(dir).unwrap_or(0);
    if !force_full
        && depth > 0
        && let Some(guard) = size_cache().try_read()
        && let Some(existing) = guard.get(&norm_dir)
        && !existing.dirty
        && dir_sig != 0
        && existing.sig == dir_sig
    {
        if let Some(p) = progress {
            p.record_file_bytes(existing.size);
            p.record_folder(dir);
        }
        return existing.size;
    }

    let Ok(rd) = std::fs::read_dir(dir) else {
        return 0;
    };
    let entries: Vec<std::fs::DirEntry> = rd.filter_map(|e| e.ok()).collect();
    let eval_entry = |e: &std::fs::DirEntry| -> u64 {
        if let Some(p) = progress
            && p.is_cancelled()
        {
            return 0;
        }
        let Ok(ft) = e.file_type() else {
            return 0;
        };
        if ft.is_symlink() {
            return 0;
        }
        if ft.is_dir() {
            let sub_path = e.path();
            // Skip symlinks/junctions (reparse points): avoids cycles and double-counting.
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if let Ok(sm) = e.metadata() {
                    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
                    if (sm.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
                        return 0;
                    }
                }
            }
            walk_parallel_bottom_up(
                &sub_path,
                depth + 1,
                force_full,
                sequential,
                collected,
                progress,
            )
        } else {
            let len = e.metadata().map(|m| m.len()).unwrap_or(0);
            if let Some(p) = progress {
                p.record_file_bytes(len);
            }
            len
        }
    };
    let total: u64 = if sequential {
        entries.iter().map(eval_entry).sum()
    } else {
        let walk_entries = || entries.par_iter().map(eval_entry).sum();
        match bounded_size_pool() {
            Some(pool) => pool.install(walk_entries),
            None => walk_entries(),
        }
    };
    if let Some(p) = progress {
        p.record_folder(dir);
    }

    // Cache intermediate directories (up to depth 16 to bound memory on huge trees while covering
    // all normal user navigation depths).
    if depth <= 16 {
        let mut batch = collected.lock();
        batch.push((
            norm_dir,
            CacheEntry {
                sig: dir_sig,
                size: total,
                dirty: false,
            },
        ));
        // Flush in chunks if the batch grows large during a full-drive walk
        if batch.len() >= 2048 {
            let drained: Vec<(PathBuf, CacheEntry)> = batch.drain(..).collect();
            drop(batch);
            let mut guard = size_cache().write();
            for (p, entry) in drained {
                guard.insert(p, entry);
            }
            CACHED_FOLDER_COUNT.store(guard.len(), Ordering::Relaxed);
        }
    }

    total
}

// ─── Persistent Disk Cache Serialization ─────────────────────────────────────

fn persistent_cache_file_path() -> PathBuf {
    let mut base = dirs::cache_dir().unwrap_or_else(std::env::temp_dir);
    base.push("files-rs");
    let _ = std::fs::create_dir_all(&base);
    base.push("folder_size_index.tsv");
    base
}

/// Load the persisted hashed folder-size cache from disk once per process.
pub fn ensure_persistent_cache_loaded() {
    if PERSISTENT_CACHE_LOADED.swap(true, Ordering::SeqCst) {
        return;
    }
    let path = persistent_cache_file_path();
    let Ok(contents) = std::fs::read_to_string(&path) else {
        return;
    };
    let mut loaded = FxHashMap::with_capacity_and_hasher(16_384, Default::default());
    for line in contents.lines() {
        let mut parts = line.splitn(3, '\t');
        let (Some(sig_s), Some(size_s), Some(path_s)) =
            (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        if let (Ok(sig), Ok(size)) = (sig_s.parse::<u64>(), size_s.parse::<u64>()) {
            loaded.insert(
                normalize_key(Path::new(path_s)),
                CacheEntry {
                    sig,
                    size,
                    dirty: false,
                },
            );
        }
    }
    if !loaded.is_empty() {
        let mut guard = size_cache().write();
        for (k, v) in loaded {
            guard.entry(k).or_insert(v);
        }
        CACHED_FOLDER_COUNT.store(guard.len(), Ordering::Relaxed);
    }
}

/// Persist the current hashed folder-size index to disk atomically, keeping shallowest paths
/// (drive roots and top-level directories) when truncating to 150,000 entries.
pub fn save_persistent_cache() {
    let mut snapshot: Vec<(PathBuf, u64, u64)> = {
        let guard = size_cache().read();
        guard
            .iter()
            .filter(|(_, e)| !e.dirty)
            .map(|(p, e)| (p.clone(), e.sig, e.size))
            .collect()
    };
    if snapshot.is_empty() {
        return;
    }
    truncate_snapshot_by_depth(&mut snapshot, 150_000);
    let path = persistent_cache_file_path();
    let tmp_path = path.with_extension("tsv.tmp");
    let mut out = String::with_capacity(snapshot.len() * 48);
    for (p, sig, size) in snapshot {
        let p_str = p.to_string_lossy();
        if !p_str.contains('\n') && !p_str.contains('\t') {
            out.push_str(&format!("{}\t{}\t{}\n", sig, size, p_str));
        }
    }
    if std::fs::write(&tmp_path, out).is_ok() {
        let _ = std::fs::rename(&tmp_path, &path);
    }
}

fn maybe_persist_cache_throttled() {
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let last = LAST_PERSIST_EPOCH_SECS.load(Ordering::Relaxed);
    if now_secs.saturating_sub(last) >= 15
        && LAST_PERSIST_EPOCH_SECS
            .compare_exchange(last, now_secs, Ordering::SeqCst, Ordering::Relaxed)
            .is_ok()
    {
        std::thread::spawn(|| {
            save_persistent_cache();
        });
    }
}

/// Returns `true` if `size_cache()` already has a clean root entry for `root`
/// OR at least 25 cached subdirectories under `root`'s normalized prefix.
/// Prevents redundant 5–10 min re-walks after restarts or binary updates.
pub fn drive_has_cached_entries(root: &Path) -> bool {
    let norm_root = normalize_key(root);
    let prefix = {
        let mut s = norm_root.to_string_lossy().to_ascii_lowercase();
        if !s.ends_with(['\\', '/']) {
            s.push(std::path::MAIN_SEPARATOR);
        }
        s
    };
    let guard = size_cache().read();
    if guard.get(&norm_root).is_some_and(|e| !e.dirty) {
        return true;
    }
    let mut hits = 0usize;
    for k in guard.keys() {
        let ks = k.to_string_lossy().to_ascii_lowercase();
        if ks.starts_with(&prefix) {
            hits += 1;
            if hits >= 25 {
                return true;
            }
        }
    }
    false
}

/// Returns the subset of `roots` that exist, are non-rotational (SSD/NVMe), and are not
/// already cleanly cached in `size_cache()`.
pub fn uncached_non_rotational_roots(roots: &[PathBuf]) -> Vec<PathBuf> {
    ensure_persistent_cache_loaded();
    roots
        .iter()
        .filter(|root| {
            if !root.exists() {
                return false;
            }
            if crate::platform::drives::is_rotational_drive(root) {
                return false;
            }
            !drive_has_cached_entries(root)
        })
        .cloned()
        .collect()
}

/// Scan all provided drive roots in a background thread, populating the persistent hashed cache
/// bottom-up. When `force_full` is `false`, any folder whose `mtime` signature matches the
/// persisted cache is reused without re-walking its subtree, and rotational HDDs are skipped.
pub fn index_all_drives_background(drive_roots: Vec<PathBuf>, force_full: bool) {
    index_all_drives_background_with_progress(drive_roots, force_full, None);
}

/// Same as [`index_all_drives_background`], optionally reporting live progress to `ProgressEngine`
/// so Status Center displays a progress bar and completion notification.
pub fn index_all_drives_background_with_progress(
    drive_roots: Vec<PathBuf>,
    force_full: bool,
    progress: Option<(std::sync::Arc<crate::core::progress::ProgressEngine>, uuid::Uuid)>,
) {
    if DRIVE_INDEXING_ACTIVE.swap(true, Ordering::SeqCst) {
        if let Some((ref engine, job_id)) = progress {
            let engine = engine.clone();
            std::thread::spawn(move || {
                crate::core::transfer::io_handle().block_on(async move {
                    engine.complete_job(job_id).await;
                });
            });
        }
        return;
    }
    std::thread::spawn(move || {
        let rt = crate::core::transfer::io_handle();
        ensure_persistent_cache_loaded();

        let active_roots: Vec<(PathBuf, bool)> = drive_roots
            .into_iter()
            .filter_map(|root| {
                if !root.exists() {
                    return None;
                }
                let sequential = crate::platform::drives::is_rotational_drive(&root);
                if !force_full && sequential {
                    return None;
                }
                if !force_full && cached_folder_count() > 0 && drive_has_cached_entries(&root) {
                    return None;
                }
                Some((root, sequential))
            })
            .collect();

        let total_bytes_estimate: u64 = active_roots
            .iter()
            .map(|(root, _)| drive_used_bytes(root))
            .sum();

        let reporter = progress
            .as_ref()
            .map(|(engine, job_id)| WalkProgressReporter::new(total_bytes_estimate, engine.clone(), *job_id));

        let mut cancelled = false;

        for (root, sequential) in active_roots {
            if let Some(ref rep) = reporter
                && rep.wait_if_paused()
            {
                cancelled = true;
                break;
            }
            let norm_root = normalize_key(&root);
            let collected = Mutex::new(Vec::<(PathBuf, CacheEntry)>::with_capacity(2048));
            let total = walk_parallel_bottom_up(
                &root,
                0,
                force_full,
                sequential,
                &collected,
                reporter.as_ref(),
            );
            if let Some(ref rep) = reporter
                && rep.is_cancelled()
            {
                cancelled = true;
                break;
            }
            let root_sig = fast_dir_signature(&root).unwrap_or(0);
            {
                let mut guard = size_cache().write();
                for (p, entry) in collected.into_inner() {
                    guard.insert(p, entry);
                }
                guard.insert(
                    norm_root,
                    CacheEntry {
                        sig: root_sig,
                        size: total,
                        dirty: false,
                    },
                );
                CACHED_FOLDER_COUNT.store(guard.len(), Ordering::Relaxed);
            }
            save_persistent_cache();
        }
        if let Some((ref engine, job_id)) = progress {
            if cancelled {
                rt.block_on(engine.fail_job(job_id, "Cancelled".to_string()));
            } else {
                if let Some(ref rep) = reporter {
                    rep.report_final();
                }
                rt.block_on(engine.complete_job(job_id));
            }
        }
        DRIVE_INDEXING_ACTIVE.store(false, Ordering::SeqCst);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[tokio::test]
    async fn test_calculate_size_empty_folder() {
        let temp_dir = TempDir::new().unwrap();
        let path = FilesPath::from(temp_dir.path().to_str().unwrap());
        let size = FolderSizeService::calculate_size(&path).await.unwrap();
        assert_eq!(size, 0);
    }

    #[tokio::test]
    async fn test_calculate_size_with_files() {
        let temp_dir = TempDir::new().unwrap();
        let file1 = temp_dir.path().join("a.txt");
        let file2 = temp_dir.path().join("b.txt");
        std::fs::write(&file1, "hello").unwrap(); // 5 bytes
        std::fs::write(&file2, "world!").unwrap(); // 6 bytes

        let path = FilesPath::from(temp_dir.path().to_str().unwrap());
        let size = FolderSizeService::calculate_size(&path).await.unwrap();
        assert_eq!(size, 11);
    }

    #[tokio::test]
    async fn test_calculate_size_nested_folders() {
        let temp_dir = TempDir::new().unwrap();
        let sub_dir = temp_dir.path().join("sub");
        std::fs::create_dir(&sub_dir).unwrap();

        let file1 = temp_dir.path().join("a.txt");
        let file2 = sub_dir.join("b.txt");
        std::fs::write(&file1, "1234").unwrap(); // 4 bytes
        std::fs::write(&file2, "567890").unwrap(); // 6 bytes

        let path = FilesPath::from(temp_dir.path().to_str().unwrap());
        let size = FolderSizeService::calculate_size(&path).await.unwrap();
        assert_eq!(size, 10);
    }

    #[test]
    fn test_truncate_snapshot_by_depth_preserves_roots() {
        let mut entries = vec![
            (PathBuf::from(r"C:\a\b\c\d\deep1"), 1, 100),
            (PathBuf::from(r"C:\"), 2, 5000),
            (PathBuf::from(r"D:\a\b\c\deep2"), 3, 200),
            (PathBuf::from(r"D:\"), 4, 9000),
            (PathBuf::from(r"C:\Users"), 5, 3000),
        ];
        truncate_snapshot_by_depth(&mut entries, 3);
        assert_eq!(entries.len(), 3);
        let kept: FxHashSet<PathBuf> = entries.into_iter().map(|(p, _, _)| p).collect();
        assert!(kept.contains(&PathBuf::from(r"C:\")));
        assert!(kept.contains(&PathBuf::from(r"D:\")));
        assert!(kept.contains(&PathBuf::from(r"C:\Users")));
    }
}
