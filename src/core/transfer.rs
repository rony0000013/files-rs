//! Byte-level file transfer engine (copy / move / delete) with progress,
//! speed, ETA, pause/resume, and cancellation. Workers run on async tasks and
//! report into `ProgressEngine`; the StatusCenter renders jobs live.

use crate::core::progress::ProgressEngine;
use anyhow::Context;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Process-wide tokio runtime for transfer I/O.
///
/// GPUI executors provide no tokio runtime context, and every `tokio::fs` /
/// `tokio::time` call panics outside one ("there is no reactor running") —
/// which used to abort the whole app on the first paste. Transfer jobs run
/// on this runtime; UI code `await`s the JoinHandle from GPUI executors.
static TOKIO_RT: std::sync::OnceLock<tokio::runtime::Runtime> = std::sync::OnceLock::new();

pub fn io_handle() -> tokio::runtime::Handle {
    TOKIO_RT
        .get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .worker_threads(2)
                .thread_name("files-rs-io")
                .build()
                .expect("tokio runtime for file transfers")
        })
        .handle()
        .clone()
}

async fn join_transfer_recorded<T: Default>(
    handle: tokio::task::JoinHandle<(TransferOutcome, T)>,
) -> (TransferOutcome, T) {
    match handle.await {
        Ok(res) => res,
        Err(e) => (
            TransferOutcome::Failed(format!("transfer task failed: {e}")),
            T::default(),
        ),
    }
}

/// Interactive conflict prompt emitted by copy/move jobs when a destination collides.
pub struct ConflictPromptRequest {
    pub info: files_core::conflict_resolution::ConflictInfo,
    pub reply: tokio::sync::oneshot::Sender<(files_core::conflict_resolution::Resolution, bool)>,
}

/// Channel sender for forwarding conflict prompts to the UI thread.
pub type ConflictPromptTx = tokio::sync::mpsc::UnboundedSender<ConflictPromptRequest>;

enum ConflictDecision {
    Proceed(PathBuf),
    Skip,
    Cancel,
}

async fn resolve_transfer_conflict(
    src: &std::path::Path,
    dst: PathBuf,
    conflict_tx: Option<&ConflictPromptTx>,
    apply_all: &mut Option<files_core::conflict_resolution::Resolution>,
) -> ConflictDecision {
    use files_core::conflict_resolution::{ConflictResolutionService, Resolution};
    let svc = ConflictResolutionService::new();
    let src_fp = crate::core::path_util::FilesPath::from(src.to_path_buf());
    let dst_fp = crate::core::path_util::FilesPath::from(dst.clone());
    let Some(info) = svc.detect_conflict(&src_fp, &dst_fp) else {
        return ConflictDecision::Proceed(dst);
    };
    let chosen = if let Some(cached) = *apply_all {
        cached
    } else if let Some(tx) = conflict_tx {
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        if tx
            .send(ConflictPromptRequest {
                info,
                reply: reply_tx,
            })
            .is_err()
        {
            return ConflictDecision::Proceed(svc.generate_unique_name(&dst_fp));
        }
        match reply_rx.await {
            Ok((res, apply)) => {
                if apply && !matches!(res, Resolution::ApplyToAll) {
                    *apply_all = Some(res);
                }
                res
            }
            Err(_) => return ConflictDecision::Cancel,
        }
    } else {
        return ConflictDecision::Proceed(svc.generate_unique_name(&dst_fp));
    };

    match chosen {
        Resolution::Replace => {
            if let Ok(md) = tokio::fs::symlink_metadata(&dst).await {
                let res = if md.is_dir() && !md.file_type().is_symlink() {
                    tokio::fs::remove_dir_all(&dst).await
                } else {
                    tokio::fs::remove_file(&dst).await
                };
                if let Err(e) = res {
                    tracing::warn!("Failed to replace existing {}: {}", dst.display(), e);
                }
            }
            ConflictDecision::Proceed(dst)
        }
        Resolution::Skip => ConflictDecision::Skip,
        Resolution::Rename | Resolution::ApplyToAll => {
            ConflictDecision::Proceed(svc.generate_unique_name(&dst_fp))
        }
        Resolution::Cancel => ConflictDecision::Cancel,
    }
}

/// Copy on the I/O runtime with optional interactive conflict resolution.
pub async fn run_copy_job_interactive_rt(
    engine: std::sync::Arc<ProgressEngine>,
    job: uuid::Uuid,
    sources: Vec<PathBuf>,
    dest_dir: PathBuf,
    conflict_tx: Option<ConflictPromptTx>,
) -> (TransferOutcome, Vec<(PathBuf, PathBuf)>) {
    let handle = io_handle();
    join_transfer_recorded(handle.spawn(async move {
        run_copy_job_interactive(&engine, job, sources, dest_dir, conflict_tx).await
    }))
    .await
}

/// Move on the I/O runtime with optional interactive conflict resolution.
pub async fn run_move_job_interactive_rt(
    engine: std::sync::Arc<ProgressEngine>,
    job: uuid::Uuid,
    sources: Vec<PathBuf>,
    dest_dir: PathBuf,
    conflict_tx: Option<ConflictPromptTx>,
) -> (TransferOutcome, Vec<(PathBuf, PathBuf)>) {
    let handle = io_handle();
    join_transfer_recorded(handle.spawn(async move {
        run_move_job_interactive(&engine, job, sources, dest_dir, conflict_tx).await
    }))
    .await
}

/// Copy `sources` into `dest_dir` with optional interactive conflict prompts.
pub async fn run_copy_job_interactive(
    engine: &ProgressEngine,
    job: uuid::Uuid,
    sources: Vec<PathBuf>,
    dest_dir: PathBuf,
    conflict_tx: Option<ConflictPromptTx>,
) -> (TransferOutcome, Vec<(PathBuf, PathBuf)>) {
    let (files, total) = scan_tree(&sources);
    let total_bytes = total.max(1);
    let total_items = files.max(sources.len() as u64).max(1);
    engine
        .report_with_items(job, 0, total_bytes, 0, total_items, "")
        .await;
    let mut rep = Reporter {
        engine,
        job,
        total_bytes,
        done_bytes: 0,
        total_items,
        done_items: 0,
        last_report: Instant::now(),
        file: String::new(),
    };
    let mut errors = Vec::new();
    let mut copied = Vec::new();
    let mut apply_all: Option<files_core::conflict_resolution::Resolution> = None;
    let mut roots: Vec<(PathBuf, PathBuf)> = Vec::with_capacity(sources.len());
    for src in &sources {
        if wait_if_paused(engine, job).await {
            return (TransferOutcome::Cancelled, copied);
        }
        let name = src
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "item".to_string());
        let raw_dst = dest_dir.join(&name);
        let resolved_dst = if src.parent().is_some_and(|p| is_same_directory(p, &dest_dir)) {
            unique_dest(raw_dst)
        } else {
            match resolve_transfer_conflict(src, raw_dst, conflict_tx.as_ref(), &mut apply_all)
                .await
            {
                ConflictDecision::Proceed(p) => p,
                ConflictDecision::Skip => {
                    rep.file = name;
                    rep.file_done().await;
                    continue;
                }
                ConflictDecision::Cancel => return (TransferOutcome::Cancelled, copied),
            }
        };
        roots.push((src.clone(), resolved_dst));
    }
    if !roots.is_empty() {
        copy_tree_adaptive(roots.clone(), engine, job, &mut rep, &mut errors).await;
    }
    if cancelled(engine, job) {
        return (TransferOutcome::Cancelled, copied);
    }
    for (src, dst) in roots {
        if dst.symlink_metadata().is_ok() {
            copied.push((src, dst));
        }
    }
    if errors.is_empty() {
        engine
            .report_with_items(
                job,
                rep.total_bytes,
                rep.total_bytes,
                rep.total_items,
                rep.total_items,
                "",
            )
            .await;
    }
    #[cfg(windows)]
    let outcome = if !errors.is_empty() && has_access_denied_error(&errors) {
        match launch_uac_elevated_file_op("copy", &sources, Some(&dest_dir)) {
            Ok(()) => TransferOutcome::Done,
            Err(e) => TransferOutcome::Failed(format!(
                "{} error{} (first: {}; UAC fallback: {e})",
                errors.len(),
                if errors.len() == 1 { "" } else { "s" },
                errors[0]
            )),
        }
    } else if errors.is_empty() {
        TransferOutcome::Done
    } else {
        TransferOutcome::Failed(format!(
            "{} error{} (first: {})",
            errors.len(),
            if errors.len() == 1 { "" } else { "s" },
            errors[0]
        ))
    };
    #[cfg(not(windows))]
    let outcome = if errors.is_empty() {
        TransferOutcome::Done
    } else {
        TransferOutcome::Failed(format!(
            "{} error{} (first: {})",
            errors.len(),
            if errors.len() == 1 { "" } else { "s" },
            errors[0]
        ))
    };
    (outcome, copied)
}

/// Move `sources` into `dest_dir` with optional interactive conflict prompts.
pub async fn run_move_job_interactive(
    engine: &ProgressEngine,
    job: uuid::Uuid,
    sources: Vec<PathBuf>,
    dest_dir: PathBuf,
    conflict_tx: Option<ConflictPromptTx>,
) -> (TransferOutcome, Vec<(PathBuf, PathBuf)>) {
    let (files, total) = scan_tree(&sources);
    let total_bytes = total.max(1);
    let total_items = files.max(sources.len() as u64).max(1);
    engine
        .report_with_items(job, 0, total_bytes, 0, total_items, "")
        .await;
    let mut rep = Reporter {
        engine,
        job,
        total_bytes,
        done_bytes: 0,
        total_items,
        done_items: 0,
        last_report: Instant::now(),
        file: String::new(),
    };
    let mut errors = Vec::new();
    let mut moved = Vec::new();
    let mut apply_all: Option<files_core::conflict_resolution::Resolution> = None;
    for src in &sources {
        if wait_if_paused(engine, job).await {
            return (TransferOutcome::Cancelled, moved);
        }
        if src.parent().is_some_and(|p| is_same_directory(p, &dest_dir)) {
            rep.file = src
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            rep.file_done().await;
            continue;
        }
        let name = src
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "item".to_string());
        let (_fcount, fbytes) = scan_tree(std::slice::from_ref(src));
        let raw_dst = dest_dir.join(&name);
        if is_same_or_descendant(src, &raw_dst) {
            errors.push(format!(
                "cannot move directory into itself: {}",
                src.display()
            ));
            continue;
        }
        let dst = match resolve_transfer_conflict(
            src,
            raw_dst,
            conflict_tx.as_ref(),
            &mut apply_all,
        )
        .await
        {
            ConflictDecision::Proceed(p) => p,
            ConflictDecision::Skip => {
                rep.file = name;
                rep.file_done().await;
                continue;
            }
            ConflictDecision::Cancel => return (TransferOutcome::Cancelled, moved),
        };
        match tokio::fs::rename(src, &dst).await {
            Ok(_) => {
                moved.push((src.clone(), dst));
                rep.file = name.clone();
                rep.done_bytes = rep.done_bytes.saturating_add(fbytes).min(rep.total_bytes);
                rep.file_done().await;
            }
            Err(e) if is_cross_device_error(&e) => {
                let err_before = errors.len();
                copy_tree_adaptive(
                    vec![(src.clone(), dst.clone())],
                    engine,
                    job,
                    &mut rep,
                    &mut errors,
                )
                .await;
                if cancelled(engine, job) {
                    return (TransferOutcome::Cancelled, moved);
                }
                if errors.len() == err_before {
                    let remove_res = match tokio::fs::symlink_metadata(src).await {
                        Ok(md) if md.is_dir() && !md.file_type().is_symlink() => {
                            tokio::fs::remove_dir_all(src).await
                        }
                        Ok(_) => tokio::fs::remove_file(src).await,
                        Err(e) => Err(e),
                    };
                    if let Err(e) = remove_res {
                        errors.push(format!("remove source {}: {}", src.display(), e));
                    } else if dst.symlink_metadata().is_ok() {
                        moved.push((src.clone(), dst));
                    }
                }
            }
            Err(e) => {
                errors.push(format!("{}: {e}", src.display()));
            }
        }
        if cancelled(engine, job) {
            return (TransferOutcome::Cancelled, moved);
        }
    }
    #[cfg(windows)]
    let outcome = if !errors.is_empty() && has_access_denied_error(&errors) {
        match launch_uac_elevated_file_op("move", &sources, Some(&dest_dir)) {
            Ok(()) => TransferOutcome::Done,
            Err(e) => TransferOutcome::Failed(format!(
                "{} error{} (first: {}; UAC fallback: {e})",
                errors.len(),
                if errors.len() == 1 { "" } else { "s" },
                errors[0]
            )),
        }
    } else if errors.is_empty() {
        TransferOutcome::Done
    } else {
        TransferOutcome::Failed(format!(
            "{} error{} (first: {})",
            errors.len(),
            if errors.len() == 1 { "" } else { "s" },
            errors[0]
        ))
    };
    #[cfg(not(windows))]
    let outcome = if errors.is_empty() {
        TransferOutcome::Done
    } else {
        TransferOutcome::Failed(format!(
            "{} error{} (first: {})",
            errors.len(),
            if errors.len() == 1 { "" } else { "s" },
            errors[0]
        ))
    };
    (outcome, moved)
}

/// Copy on the I/O runtime, returning both [`TransferOutcome`] and the `(src, dst)` pairs created.
pub async fn run_copy_job_recorded_rt(
    engine: std::sync::Arc<ProgressEngine>,
    job: uuid::Uuid,
    sources: Vec<PathBuf>,
    dest_dir: PathBuf,
) -> (TransferOutcome, Vec<(PathBuf, PathBuf)>) {
    let handle = io_handle();
    join_transfer_recorded(
        handle.spawn(async move { run_copy_job_recorded(&engine, job, sources, dest_dir).await }),
    )
    .await
}

/// Copy on the I/O runtime (GPUI-safe wrapper around [`run_copy_job`]).
pub async fn run_copy_job_rt(
    engine: std::sync::Arc<ProgressEngine>,
    job: uuid::Uuid,
    sources: Vec<PathBuf>,
    dest_dir: PathBuf,
) -> TransferOutcome {
    run_copy_job_recorded_rt(engine, job, sources, dest_dir).await.0
}

/// Move on the I/O runtime, returning both [`TransferOutcome`] and the `(src, dst)` pairs moved.
pub async fn run_move_job_recorded_rt(
    engine: std::sync::Arc<ProgressEngine>,
    job: uuid::Uuid,
    sources: Vec<PathBuf>,
    dest_dir: PathBuf,
) -> (TransferOutcome, Vec<(PathBuf, PathBuf)>) {
    let handle = io_handle();
    join_transfer_recorded(
        handle.spawn(async move { run_move_job_recorded(&engine, job, sources, dest_dir).await }),
    )
    .await
}

/// Move on the I/O runtime (GPUI-safe wrapper around [`run_move_job`]).
pub async fn run_move_job_rt(
    engine: std::sync::Arc<ProgressEngine>,
    job: uuid::Uuid,
    sources: Vec<PathBuf>,
    dest_dir: PathBuf,
) -> TransferOutcome {
    run_move_job_recorded_rt(engine, job, sources, dest_dir).await.0
}

/// Delete on the I/O runtime, returning both [`TransferOutcome`] and the paths moved to Trash.
pub async fn run_delete_job_recorded_rt(
    engine: std::sync::Arc<ProgressEngine>,
    job: uuid::Uuid,
    paths: Vec<PathBuf>,
    use_trash: bool,
) -> (TransferOutcome, Vec<PathBuf>) {
    let handle = io_handle();
    join_transfer_recorded(
        handle.spawn(async move { run_delete_job_recorded(&engine, job, paths, use_trash).await }),
    )
    .await
}

/// Delete on the I/O runtime (GPUI-safe wrapper around [`run_delete_job`]).
pub async fn run_delete_job_rt(
    engine: std::sync::Arc<ProgressEngine>,
    job: uuid::Uuid,
    paths: Vec<PathBuf>,
    use_trash: bool,
) -> TransferOutcome {
    run_delete_job_recorded_rt(engine, job, paths, use_trash).await.0
}

/// Chunk size for small/medium streaming copies (256 KiB).
const CHUNK: usize = 256 * 1024;
/// Chunk size for large files >= 4 MiB (1 MiB).
const LARGE_CHUNK: usize = 1024 * 1024;
/// Minimum interval between progress broadcasts (ms) — avoids render storms.
const REPORT_MS: u128 = 150;

static VERIFY_COPIED_FILES: AtomicBool = AtomicBool::new(false);
static SPEED_LIMIT_BYTES_PER_SEC: AtomicU64 = AtomicU64::new(0);

/// Configure global copy verification and optional bandwidth cap (`0` = unlimited).
pub fn set_transfer_options(verify: bool, speed_limit_mbps: u32) {
    VERIFY_COPIED_FILES.store(verify, Ordering::Relaxed);
    SPEED_LIMIT_BYTES_PER_SEC.store((speed_limit_mbps as u64) * 1024 * 1024, Ordering::Relaxed);
}

fn bounded_copy_pool() -> Option<&'static rayon::ThreadPool> {
    static POOL: OnceLock<Option<rayon::ThreadPool>> = OnceLock::new();
    POOL.get_or_init(|| {
        let threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(8)
            .clamp(4, 12);
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .thread_name(|i| format!("files-copy-{i}"))
            .build()
            .ok()
    })
    .as_ref()
}

pub enum TransferOutcome {
    Done,
    Cancelled,
    Failed(String),
}

/// Walk `paths`, counting files + total bytes (dirs traversed, links skipped).
pub fn scan_tree(paths: &[PathBuf]) -> (u64, u64) {
    let mut files = 0u64;
    let mut bytes = 0u64;
    let mut stack: Vec<PathBuf> = paths.to_vec();
    while let Some(p) = stack.pop() {
        let Ok(md) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        if md.file_type().is_symlink() {
            continue;
        }
        if md.is_dir() {
            if let Ok(rd) = std::fs::read_dir(&p) {
                for e in rd.flatten() {
                    stack.push(e.path());
                }
            }
        } else if md.is_file() {
            files += 1;
            bytes += md.len();
        }
    }
    (files, bytes)
}

/// Unique destination when `dst` exists (or is a broken symlink): "name (2).ext", ...
pub fn unique_dest(dst: PathBuf) -> PathBuf {
    if dst.symlink_metadata().is_err() {
        return dst;
    }
    let name = dst
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "item".to_string());
    let (stem, ext) = if dst.is_dir() {
        (name, String::new())
    } else {
        match name.rsplit_once('.') {
            Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{}", e)),
            _ => (name, String::new()),
        }
    };
    let parent = dst.parent().map(|p| p.to_path_buf());
    for i in 2u32..100_000 {
        let cand_name = format!("{} ({}){}", stem, i, ext);
        let cand = match &parent {
            Some(p) => p.join(&cand_name),
            None => PathBuf::from(&cand_name),
        };
        if cand.symlink_metadata().is_err() {
            return cand;
        }
    }
    let fallback = format!(
        "{} ({}){}",
        stem,
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0),
        ext
    );
    match parent {
        Some(p) => p.join(fallback),
        None => PathBuf::from(fallback),
    }
}

struct Reporter<'a> {
    engine: &'a ProgressEngine,
    job: uuid::Uuid,
    total_bytes: u64,
    done_bytes: u64,
    total_items: u64,
    done_items: u64,
    #[allow(dead_code)]
    last_report: Instant,
    file: String,
}

impl<'a> Reporter<'a> {
    async fn file_done(&mut self) {
        self.done_items = (self.done_items + 1).min(self.total_items.max(1));
        self.last_report = Instant::now();
        self.engine
            .report_with_items(
                self.job,
                self.done_bytes,
                self.total_bytes,
                self.done_items,
                self.total_items,
                &self.file,
            )
            .await;
    }
}

fn cancelled(engine: &ProgressEngine, job: uuid::Uuid) -> bool {
    engine.cancel_flag(job).load(Ordering::SeqCst)
}

async fn wait_if_paused(engine: &ProgressEngine, job: uuid::Uuid) -> bool {
    let pflag = engine.pause_flag(job);
    let cflag = engine.cancel_flag(job);
    while pflag.load(Ordering::SeqCst) {
        if cflag.load(Ordering::SeqCst) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    cflag.load(Ordering::SeqCst)
}

fn is_same_or_descendant(src: &Path, dst: &Path) -> bool {
    let Ok(c_src) = std::fs::canonicalize(src) else {
        return false;
    };
    if let Ok(c_dst) = std::fs::canonicalize(dst) {
        return c_dst == c_src || c_dst.starts_with(&c_src);
    }
    let mut cur = dst.parent();
    while let Some(anc) = cur {
        if let Ok(c_anc) = std::fs::canonicalize(anc) {
            return c_anc == c_src || c_anc.starts_with(&c_src);
        }
        cur = anc.parent();
    }
    false
}

fn is_same_directory(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => false,
    }
}

fn is_cross_device_error(e: &std::io::Error) -> bool {
    let is_cross = e.kind() == std::io::ErrorKind::CrossesDevices;
    #[cfg(windows)]
    {
        is_cross || e.raw_os_error() == Some(17)
    }
    #[cfg(not(windows))]
    {
        is_cross
    }
}

fn wait_if_paused_sync(pflag: &AtomicBool, cflag: &AtomicBool) -> bool {
    while pflag.load(Ordering::SeqCst) {
        if cflag.load(Ordering::SeqCst) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    cflag.load(Ordering::SeqCst)
}

/// Stream-copy one file synchronously with OS-optimal fast path, optional CRC32 verification, and speed cap.
fn copy_file_sync(
    src: &Path,
    dst: &Path,
    pflag: &AtomicBool,
    cflag: &AtomicBool,
    done_bytes: &AtomicU64,
    verify: bool,
    speed_limit_bps: u64,
) -> anyhow::Result<()> {
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("create dir {}", parent.display()))?;
    }
    let src_len = std::fs::metadata(src).map(|m| m.len()).unwrap_or(0);

    // OS-optimal fast path: when CRC32 verification and bandwidth limiting are off,
    // use std::fs::copy which delegates to APFS fclonefileat (O(1) CoW) on macOS,
    // copy_file_range/FICLONE kernel zero-copy on Linux, and CopyFileExW on Windows.
    #[cfg(unix)]
    let use_os_copy = !verify && speed_limit_bps == 0;
    #[cfg(windows)]
    let use_os_copy = !verify && speed_limit_bps == 0 && src_len < 8 * 1024 * 1024;
    if use_os_copy {
        if wait_if_paused_sync(pflag, cflag) {
            anyhow::bail!("cancelled");
        }
        std::fs::copy(src, dst)
            .with_context(|| format!("copy {} -> {}", src.display(), dst.display()))?;
        done_bytes.fetch_add(src_len, Ordering::Relaxed);
        return Ok(());
    }

    let chunk_size = if src_len >= 4 * 1024 * 1024 {
        LARGE_CHUNK
    } else {
        CHUNK
    };
    let mut rd = std::fs::File::open(src).with_context(|| format!("open {}", src.display()))?;
    let mut wr =
        std::fs::File::create(dst).with_context(|| format!("create {}", dst.display()))?;
    // Pre-allocate destination size to reduce NTFS/ext4 fragmentation on large writes.
    if src_len > 0 {
        let _ = wr.set_len(src_len);
    }
    let mut buf = vec![0u8; chunk_size];
    let mut src_crc = if verify { Some(flate2::Crc::new()) } else { None };
    let start = Instant::now();
    let mut file_written: u64 = 0;

    let res: anyhow::Result<()> = (|| {
        loop {
            if wait_if_paused_sync(pflag, cflag) {
                anyhow::bail!("cancelled");
            }
            let n = rd.read(&mut buf)?;
            if n == 0 {
                break;
            }
            if let Some(ref mut crc) = src_crc {
                crc.update(&buf[..n]);
            }
            wr.write_all(&buf[..n])?;
            file_written += n as u64;
            done_bytes.fetch_add(n as u64, Ordering::Relaxed);

            if speed_limit_bps > 0 {
                let expected = Duration::from_secs_f64(file_written as f64 / speed_limit_bps as f64);
                let elapsed = start.elapsed();
                if expected > elapsed {
                    std::thread::sleep(expected - elapsed);
                }
            }
        }
        wr.flush()?;
        Ok(())
    })();

    drop(wr);
    if res.is_err() {
        let _ = std::fs::remove_file(dst);
        return res;
    }

    if let Some(crc) = src_crc {
        let expected_sum = crc.sum();
        let mut verify_rd = std::fs::File::open(dst)
            .with_context(|| format!("verify open {}", dst.display()))?;
        let mut verify_crc = flate2::Crc::new();
        loop {
            if wait_if_paused_sync(pflag, cflag) {
                let _ = std::fs::remove_file(dst);
                anyhow::bail!("cancelled");
            }
            let n = verify_rd.read(&mut buf)?;
            if n == 0 {
                break;
            }
            verify_crc.update(&buf[..n]);
        }
        if verify_crc.sum() != expected_sum {
            let _ = std::fs::remove_file(dst);
            anyhow::bail!("CRC32 verification mismatch for {}", dst.display());
        }
    }

    Ok(())
}

fn replicate_symlink(src: &Path, dst: &Path) -> std::io::Result<()> {
    let target = std::fs::read_link(src)?;
    #[cfg(windows)]
    {
        if std::fs::metadata(src).map(|m| m.is_dir()).unwrap_or(false) {
            std::os::windows::fs::symlink_dir(&target, dst)
        } else {
            std::os::windows::fs::symlink_file(&target, dst)
        }
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&target, dst)
    }
}

/// Adaptive directory/file copy: parallel Rayon pool on SSDs (`>= 4` files), sequential on HDDs.
async fn copy_tree_adaptive(
    roots: Vec<(PathBuf, PathBuf)>,
    engine: &ProgressEngine,
    job: uuid::Uuid,
    rep: &mut Reporter<'_>,
    errors: &mut Vec<String>,
) {
    let is_hdd = roots.iter().any(|(s, d)| {
        crate::platform::drives::is_rotational_drive(s)
            || crate::platform::drives::is_rotational_drive(d)
    });
    let verify = VERIFY_COPIED_FILES.load(Ordering::Relaxed);
    let speed_limit_bps = SPEED_LIMIT_BYTES_PER_SEC.load(Ordering::Relaxed);

    let mut dirs_to_create: Vec<PathBuf> = Vec::new();
    let mut file_pairs: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut symlink_pairs: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut stack = roots;

    while let Some((src, dst)) = stack.pop() {
        if wait_if_paused(engine, job).await {
            return;
        }
        let md = match std::fs::symlink_metadata(&src) {
            Ok(md) => md,
            Err(e) => {
                errors.push(format!("stat {}: {}", src.display(), e));
                continue;
            }
        };
        if md.file_type().is_symlink() {
            symlink_pairs.push((src, unique_dest(dst)));
            continue;
        }
        if md.is_dir() {
            if is_same_or_descendant(&src, &dst) {
                errors.push(format!(
                    "cannot copy/move directory into itself: {}",
                    src.display()
                ));
                continue;
            }
            dirs_to_create.push(dst.clone());
            let Ok(rd) = std::fs::read_dir(&src) else {
                errors.push(format!("cannot list {}", src.display()));
                continue;
            };
            for e in rd.flatten() {
                stack.push((e.path(), dst.join(e.file_name())));
            }
        } else if md.is_file() {
            file_pairs.push((src, unique_dest(dst)));
        }
    }

    for dir in &dirs_to_create {
        if let Err(e) = std::fs::create_dir_all(dir) {
            errors.push(format!("create dir {}: {}", dir.display(), e));
        }
    }

    for (src, dst) in symlink_pairs {
        if let Some(parent) = dst.parent()
            && let Err(e) = std::fs::create_dir_all(parent)
        {
            errors.push(format!("create dir {}: {}", parent.display(), e));
            continue;
        }
        if let Err(e) = replicate_symlink(&src, &dst) {
            errors.push(format!("symlink {}: {}", src.display(), e));
        }
        rep.file_done().await;
    }

    if file_pairs.is_empty() {
        return;
    }

    let done_bytes = Arc::new(AtomicU64::new(rep.done_bytes));
    let done_items = Arc::new(AtomicU64::new(rep.done_items));
    let current_file = Arc::new(Mutex::new(rep.file.clone()));
    let finished = Arc::new(AtomicBool::new(false));
    let worker_errors = Arc::new(Mutex::new(Vec::<String>::new()));

    let cflag = engine.cancel_flag(job);
    let pflag = engine.pause_flag(job);

    let done_bytes_w = done_bytes.clone();
    let done_items_w = done_items.clone();
    let current_file_w = current_file.clone();
    let finished_w = finished.clone();
    let worker_errors_w = worker_errors.clone();

    let use_parallel = !is_hdd && speed_limit_bps == 0 && file_pairs.len() >= 4;

    // Build a lightweight ProgressEngine handle via raw pointer/clone? No: pass Arc?
    // Reporter borrows `&ProgressEngine`, so we check pause/cancel atomics directly in worker!
    let cflag_w = cflag.clone();
    let pflag_w = pflag.clone();

    let handle = tokio::task::spawn_blocking(move || {
        let run_one = |(src, dst): &(PathBuf, PathBuf)| {
            while pflag_w.load(Ordering::SeqCst) {
                if cflag_w.load(Ordering::SeqCst) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            if cflag_w.load(Ordering::SeqCst) {
                return;
            }
            if let Ok(mut f) = current_file_w.lock() {
                *f = src
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
            }
            let copy_res = copy_file_sync(
                src,
                dst,
                &pflag_w,
                &cflag_w,
                &done_bytes_w,
                verify,
                speed_limit_bps,
            );

            if let Err(e) = copy_res
                && e.to_string() != "cancelled"
                && let Ok(mut errs) = worker_errors_w.lock()
            {
                errs.push(format!("{}: {:#}", src.display(), e));
            }
            done_items_w.fetch_add(1, Ordering::Relaxed);
        };

        if use_parallel {
            use rayon::prelude::*;
            let run_all = || file_pairs.par_iter().for_each(run_one);
            match bounded_copy_pool() {
                Some(pool) => pool.install(run_all),
                None => run_all(),
            }
        } else {
            file_pairs.iter().for_each(run_one);
        }
        finished_w.store(true, Ordering::SeqCst);
    });

    while !finished.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_millis(REPORT_MS as u64)).await;
        let db = done_bytes.load(Ordering::Relaxed);
        let di = done_items.load(Ordering::Relaxed).min(rep.total_items.max(1));
        let f = current_file.lock().map(|g| g.clone()).unwrap_or_default();
        engine
            .report_with_items(job, db, rep.total_bytes, di, rep.total_items, &f)
            .await;
    }
    let _ = handle.await;

    rep.done_bytes = done_bytes.load(Ordering::Relaxed);
    rep.done_items = done_items.load(Ordering::Relaxed).min(rep.total_items.max(1));
    if let Ok(mut errs) = worker_errors.lock() {
        errors.append(&mut *errs);
    }
}

/// Returns `true` if `errors` contains a Windows/OS access-denied failure that UAC elevation may resolve.
#[cfg_attr(not(windows), allow(dead_code))]
fn has_access_denied_error(errors: &[String]) -> bool {
    errors.iter().any(|e| {
        let lower = e.to_ascii_lowercase();
        lower.contains("access is denied")
            || lower.contains("os error 5")
            || lower.contains("permission denied")
            || lower.contains("permissiondenied")
    })
}

/// Launch a hidden elevated (`runas`) PowerShell helper for UAC-protected file operations.
#[cfg(windows)]
pub fn launch_uac_elevated_file_op(
    op: &str,
    sources: &[PathBuf],
    dest_dir: Option<&Path>,
) -> anyhow::Result<()> {
    #[cfg(test)]
    {
        let _ = (op, sources, dest_dir);
        anyhow::bail!("UAC elevation skipped in tests");
    }
    #[cfg(not(test))]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

        if sources.is_empty() {
            return Ok(());
        }
        let esc = |p: &Path| p.to_string_lossy().replace('\'', "''");
        let list = sources
            .iter()
            .map(|p| format!("'{}'", esc(p)))
            .collect::<Vec<_>>()
            .join(",");
        let ps_cmd = match op {
            "copy" => {
                let d = dest_dir.ok_or_else(|| anyhow::anyhow!("missing destination"))?;
                format!(
                    "Copy-Item -LiteralPath @({list}) -Destination '{}' -Recurse -Force",
                    esc(d)
                )
            }
            "move" => {
                let d = dest_dir.ok_or_else(|| anyhow::anyhow!("missing destination"))?;
                format!(
                    "Move-Item -LiteralPath @({list}) -Destination '{}' -Force",
                    esc(d)
                )
            }
            "delete" => format!("Remove-Item -LiteralPath @({list}) -Recurse -Force"),
            other => anyhow::bail!("unsupported elevated op: {other}"),
        };
        let params = format!("-NoProfile -NonInteractive -WindowStyle Hidden -Command \"{ps_cmd}\"");
        let verb_w: Vec<u16> = "runas\0".encode_utf16().collect();
        let file_w: Vec<u16> = "powershell.exe\0".encode_utf16().collect();
        let params_w: Vec<u16> = std::ffi::OsStr::new(&params)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let hinst = unsafe {
            ShellExecuteW(
                None,
                PCWSTR(verb_w.as_ptr()),
                PCWSTR(file_w.as_ptr()),
                PCWSTR(params_w.as_ptr()),
                None,
                SW_HIDE,
            )
        };
        if (hinst.0 as isize) <= 32 {
            anyhow::bail!("UAC elevation was cancelled or failed (code {})", hinst.0 as isize);
        }
        Ok(())
    }
}

/// Copy `sources` into `dest_dir` with a live job.
pub async fn run_copy_job(
    engine: &ProgressEngine,
    job: uuid::Uuid,
    sources: Vec<PathBuf>,
    dest_dir: PathBuf,
) -> TransferOutcome {
    run_copy_job_recorded(engine, job, sources, dest_dir).await.0
}

/// Copy `sources` into `dest_dir` and return `(outcome, created_src_dst_pairs)`.
pub async fn run_copy_job_recorded(
    engine: &ProgressEngine,
    job: uuid::Uuid,
    sources: Vec<PathBuf>,
    dest_dir: PathBuf,
) -> (TransferOutcome, Vec<(PathBuf, PathBuf)>) {
    let (files, total) = scan_tree(&sources);
    let total_bytes = total.max(1);
    let total_items = files.max(sources.len() as u64).max(1);
    engine
        .report_with_items(job, 0, total_bytes, 0, total_items, "")
        .await;
    let mut rep = Reporter {
        engine,
        job,
        total_bytes,
        done_bytes: 0,
        total_items,
        done_items: 0,
        last_report: Instant::now(),
        file: String::new(),
    };
    let mut errors = Vec::new();
    let mut copied = Vec::new();
    let mut reserved_dsts: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    let mut roots: Vec<(PathBuf, PathBuf)> = Vec::with_capacity(sources.len());
    for src in &sources {
        let name = src
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "item".to_string());
        let mut dst = unique_dest(dest_dir.join(&name));
        while reserved_dsts.contains(&dst) {
            let next = dst
                .file_name()
                .map(|n| format!("copy_{}", n.to_string_lossy()))
                .unwrap_or_else(|| "copy_item".to_string());
            dst = unique_dest(dest_dir.join(next));
        }
        reserved_dsts.insert(dst.clone());
        roots.push((src.clone(), dst));
    }
    copy_tree_adaptive(roots.clone(), engine, job, &mut rep, &mut errors).await;
    if cancelled(engine, job) {
        return (TransferOutcome::Cancelled, copied);
    }
    for (src, dst) in roots {
        if dst.symlink_metadata().is_ok() {
            copied.push((src, dst));
        }
    }
    if errors.is_empty() {
        engine
            .report_with_items(
                job,
                rep.total_bytes,
                rep.total_bytes,
                rep.total_items,
                rep.total_items,
                "",
            )
            .await;
    }
    #[cfg(windows)]
    let outcome = if !errors.is_empty() && has_access_denied_error(&errors) {
        match launch_uac_elevated_file_op("copy", &sources, Some(&dest_dir)) {
            Ok(()) => TransferOutcome::Done,
            Err(e) => TransferOutcome::Failed(format!(
                "{} error{} (first: {}; UAC fallback: {e})",
                errors.len(),
                if errors.len() == 1 { "" } else { "s" },
                errors[0]
            )),
        }
    } else if errors.is_empty() {
        TransferOutcome::Done
    } else {
        TransferOutcome::Failed(format!(
            "{} error{} (first: {})",
            errors.len(),
            if errors.len() == 1 { "" } else { "s" },
            errors[0]
        ))
    };
    #[cfg(not(windows))]
    let outcome = if errors.is_empty() {
        TransferOutcome::Done
    } else {
        TransferOutcome::Failed(format!(
            "{} error{} (first: {})",
            errors.len(),
            if errors.len() == 1 { "" } else { "s" },
            errors[0]
        ))
    };
    (outcome, copied)
}

/// Move `sources` into `dest_dir`: same-volume rename, else copy + delete.
pub async fn run_move_job(
    engine: &ProgressEngine,
    job: uuid::Uuid,
    sources: Vec<PathBuf>,
    dest_dir: PathBuf,
) -> TransferOutcome {
    run_move_job_recorded(engine, job, sources, dest_dir).await.0
}

/// Move `sources` into `dest_dir` and return `(outcome, moved_src_dst_pairs)`.
pub async fn run_move_job_recorded(
    engine: &ProgressEngine,
    job: uuid::Uuid,
    sources: Vec<PathBuf>,
    dest_dir: PathBuf,
) -> (TransferOutcome, Vec<(PathBuf, PathBuf)>) {
    let (files, total) = scan_tree(&sources);
    let total_bytes = total.max(1);
    let total_items = files.max(sources.len() as u64).max(1);
    engine
        .report_with_items(job, 0, total_bytes, 0, total_items, "")
        .await;
    let mut rep = Reporter {
        engine,
        job,
        total_bytes,
        done_bytes: 0,
        total_items,
        done_items: 0,
        last_report: Instant::now(),
        file: String::new(),
    };
    let mut errors = Vec::new();
    let mut moved = Vec::new();
    for src in &sources {
        if wait_if_paused(engine, job).await {
            return (TransferOutcome::Cancelled, moved);
        }
        // Moving an item into the directory it already lives in is a no-op (not a rename to "name (2)").
        if src.parent().is_some_and(|p| is_same_directory(p, &dest_dir)) {
            rep.file = src
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            rep.file_done().await;
            continue;
        }
        let name = src
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "item".to_string());
        let (_fcount, fbytes) = scan_tree(std::slice::from_ref(src));
        let dst = unique_dest(dest_dir.join(&name));
        if is_same_or_descendant(src, &dst) {
            errors.push(format!(
                "cannot move directory into itself: {}",
                src.display()
            ));
            continue;
        }
        match tokio::fs::rename(src, &dst).await {
            Ok(_) => {
                moved.push((src.clone(), dst));
                rep.file = name.clone();
                rep.done_bytes = rep.done_bytes.saturating_add(fbytes).min(rep.total_bytes);
                rep.file_done().await;
            }
            Err(e) if is_cross_device_error(&e) => {
                let dst = unique_dest(dest_dir.join(&name));
                let err_before = errors.len();
                copy_tree_adaptive(
                    vec![(src.clone(), dst.clone())],
                    engine,
                    job,
                    &mut rep,
                    &mut errors,
                )
                .await;
                if cancelled(engine, job) {
                    return (TransferOutcome::Cancelled, moved);
                }
                if errors.len() == err_before {
                    let remove_res = match tokio::fs::symlink_metadata(src).await {
                        Ok(md) if md.file_type().is_symlink() => {
                            #[cfg(windows)]
                            {
                                if md.is_dir() {
                                    tokio::fs::remove_dir(src).await
                                } else {
                                    tokio::fs::remove_file(src).await
                                }
                            }
                            #[cfg(not(windows))]
                            {
                                tokio::fs::remove_file(src).await
                            }
                        }
                        Ok(md) if md.is_dir() => tokio::fs::remove_dir_all(src).await,
                        Ok(_) => tokio::fs::remove_file(src).await,
                        Err(e) => Err(e),
                    };
                    if let Err(e) = remove_res {
                        errors.push(format!("remove source {}: {}", src.display(), e));
                    } else if dst.symlink_metadata().is_ok() {
                        moved.push((src.clone(), dst));
                    }
                }
            }
            Err(e) => {
                errors.push(format!("{}: {e}", src.display()));
            }
        }
        if cancelled(engine, job) {
            return (TransferOutcome::Cancelled, moved);
        }
    }
    if errors.is_empty() {
        engine
            .report_with_items(
                job,
                rep.total_bytes,
                rep.total_bytes,
                rep.total_items,
                rep.total_items,
                "",
            )
            .await;
    }
    let outcome = if errors.is_empty() {
        TransferOutcome::Done
    } else {
        TransferOutcome::Failed(format!(
            "{} error{} (first: {})",
            errors.len(),
            if errors.len() == 1 { "" } else { "s" },
            errors[0]
        ))
    };
    (outcome, moved)
}

/// Delete paths (trash or permanent) with per-item progress and pause/cancel support.
pub async fn run_delete_job(
    engine: &ProgressEngine,
    job: uuid::Uuid,
    paths: Vec<PathBuf>,
    use_trash: bool,
) -> TransferOutcome {
    run_delete_job_recorded(engine, job, paths, use_trash).await.0
}

/// Delete paths and return `(outcome, trashed_paths)` when `use_trash` is true.
pub async fn run_delete_job_recorded(
    engine: &ProgressEngine,
    job: uuid::Uuid,
    paths: Vec<PathBuf>,
    use_trash: bool,
) -> (TransferOutcome, Vec<PathBuf>) {
    let total = paths.len().max(1) as u64;
    let mut done = 0u64;
    let mut errors = Vec::new();
    let mut trashed = Vec::new();

    if use_trash {
        for chunk in paths.chunks(256) {
            if wait_if_paused(engine, job).await {
                return (TransferOutcome::Cancelled, trashed);
            }
            let first_name = chunk
                .first()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            engine
                .report_with_items(job, done, total, done, total, &first_name)
                .await;
            let chunk_vec = chunk.to_vec();
            let (mut ok_paths, mut err_msgs) = tokio::task::spawn_blocking(move || {
                crate::platform::recycle_bin::fast_recycle_batch(&chunk_vec)
            })
            .await
            .unwrap_or_else(|e| (Vec::new(), vec![format!("recycle task failed: {e}")]));
            trashed.append(&mut ok_paths);
            errors.append(&mut err_msgs);
            done = (done + chunk.len() as u64).min(total);
            engine
                .report_with_items(job, done, total, done, total, &first_name)
                .await;
        }
    } else {
        for p in &paths {
            if wait_if_paused(engine, job).await {
                return (TransferOutcome::Cancelled, trashed);
            }
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            engine
                .report_with_items(job, done, total, done, total, &name)
                .await;
            let r = match std::fs::symlink_metadata(p) {
                Ok(md) if md.file_type().is_symlink() => {
                    #[cfg(windows)]
                    {
                        if p.is_dir() {
                            std::fs::remove_dir(p).map_err(anyhow::Error::from)
                        } else {
                            std::fs::remove_file(p).map_err(anyhow::Error::from)
                        }
                    }
                    #[cfg(not(windows))]
                    {
                        std::fs::remove_file(p).map_err(anyhow::Error::from)
                    }
                }
                Ok(md) if md.is_dir() => std::fs::remove_dir_all(p).map_err(anyhow::Error::from),
                Ok(_) => std::fs::remove_file(p).map_err(anyhow::Error::from),
                Err(e) => Err(anyhow::Error::from(e)),
            };
            if let Err(e) = r {
                errors.push(format!("{}: {:#}", p.display(), e));
            }
            done += 1;
            engine
                .report_with_items(job, done, total, done, total, &name)
                .await;
        }
    }
    let outcome = if errors.is_empty() {
        TransferOutcome::Done
    } else {
        TransferOutcome::Failed(format!(
            "{} error{} (first: {})",
            errors.len(),
            if errors.len() == 1 { "" } else { "s" },
            errors[0]
        ))
    };
    (outcome, trashed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_move_into_same_directory_is_noop() {
        let dir = TempDir::new().unwrap();
        let file = dir.path().join("alpha.txt");
        std::fs::write(&file, "hello").unwrap();

        let engine = std::sync::Arc::new(ProgressEngine::new());
        let rt = io_handle();
        let (outcome, moved) = rt.block_on(async {
            let job = engine.start_job("Move".to_string(), crate::core::progress::OpKind::Move).await;
            run_move_job_recorded(&engine, job, vec![file.clone()], dir.path().to_path_buf()).await
        });

        assert!(matches!(outcome, TransferOutcome::Done));
        assert!(moved.is_empty());
        assert!(file.exists());
        assert!(!dir.path().join("alpha (2).txt").exists());
    }

    #[test]
    fn test_is_same_or_descendant_handles_nonexistent_nested_dst() {
        let dir = TempDir::new().unwrap();
        let src = dir.path().join("folder");
        std::fs::create_dir(&src).unwrap();
        let nested_dst = src.join("sub1").join("sub2").join("folder");
        assert!(is_same_or_descendant(&src, &nested_dst));
    }

    #[test]
    fn test_permanent_delete_on_nonexistent_reports_failure() {
        let dir = TempDir::new().unwrap();
        let missing = dir.path().join("missing.txt");
        let engine = std::sync::Arc::new(ProgressEngine::new());
        let rt = io_handle();
        let (outcome, _) = rt.block_on(async {
            let job = engine.start_job("Delete".to_string(), crate::core::progress::OpKind::Delete).await;
            run_delete_job_recorded(&engine, job, vec![missing], false).await
        });
        assert!(matches!(outcome, TransferOutcome::Failed(_)));
    }

    #[test]
    fn test_copy_job_parallel_ssd_and_crc_verification() {
        let src_dir = TempDir::new().unwrap();
        let dst_dir = TempDir::new().unwrap();
        let mut sources = Vec::new();
        for i in 0..16 {
            let p = src_dir.path().join(format!("file_{i:02}.txt"));
            std::fs::write(&p, format!("payload-{i}-data")).unwrap();
            sources.push(p);
        }

        set_transfer_options(true, 0);
        let engine = std::sync::Arc::new(ProgressEngine::new());
        let rt = io_handle();
        let (outcome, copied) = rt.block_on(async {
            let job = engine
                .start_job("Copy".to_string(), crate::core::progress::OpKind::Copy)
                .await;
            run_copy_job_recorded(&engine, job, sources, dst_dir.path().to_path_buf()).await
        });
        set_transfer_options(false, 0);

        assert!(matches!(outcome, TransferOutcome::Done));
        assert_eq!(copied.len(), 16);
        for i in 0..16 {
            let dst_p = dst_dir.path().join(format!("file_{i:02}.txt"));
            assert_eq!(
                std::fs::read_to_string(dst_p).unwrap(),
                format!("payload-{i}-data")
            );
        }
    }

    #[test]
    fn test_interactive_copy_conflict_resolutions() {
        use files_core::conflict_resolution::Resolution;
        let rt = io_handle();
        let engine = std::sync::Arc::new(ProgressEngine::new());

        // 1. Replace
        {
            let src_dir = TempDir::new().unwrap();
            let dst_dir = TempDir::new().unwrap();
            let src = src_dir.path().join("a.txt");
            let dst = dst_dir.path().join("a.txt");
            std::fs::write(&src, "new").unwrap();
            std::fs::write(&dst, "old").unwrap();
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<ConflictPromptRequest>();
            let responder = rt.spawn(async move {
                if let Some(req) = rx.recv().await {
                    let _ = req.reply.send((Resolution::Replace, false));
                }
            });
            let (outcome, _) = rt.block_on(async {
                let job = engine.start_job("Copy".to_string(), crate::core::progress::OpKind::Copy).await;
                let res = run_copy_job_interactive(&engine, job, vec![src], dst_dir.path().to_path_buf(), Some(tx)).await;
                let _ = responder.await;
                res
            });
            assert!(matches!(outcome, TransferOutcome::Done));
            assert_eq!(std::fs::read_to_string(&dst).unwrap(), "new");
        }

        // 2. Skip + ApplyToAll
        {
            let src_dir = TempDir::new().unwrap();
            let dst_dir = TempDir::new().unwrap();
            let s1 = src_dir.path().join("a.txt");
            let s2 = src_dir.path().join("b.txt");
            std::fs::write(&s1, "new1").unwrap();
            std::fs::write(&s2, "new2").unwrap();
            std::fs::write(dst_dir.path().join("a.txt"), "old1").unwrap();
            std::fs::write(dst_dir.path().join("b.txt"), "old2").unwrap();
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<ConflictPromptRequest>();
            let responder = rt.spawn(async move {
                if let Some(req) = rx.recv().await {
                    let _ = req.reply.send((Resolution::Skip, true));
                }
                // Should NOT receive a second prompt because apply_to_all was true
                assert!(rx.recv().await.is_none());
            });
            let (outcome, copied) = rt.block_on(async {
                let job = engine.start_job("Copy".to_string(), crate::core::progress::OpKind::Copy).await;
                let res = run_copy_job_interactive(&engine, job, vec![s1, s2], dst_dir.path().to_path_buf(), Some(tx)).await;
                let _ = responder.await;
                res
            });
            assert!(matches!(outcome, TransferOutcome::Done));
            assert!(copied.is_empty());
            assert_eq!(std::fs::read_to_string(dst_dir.path().join("a.txt")).unwrap(), "old1");
            assert_eq!(std::fs::read_to_string(dst_dir.path().join("b.txt")).unwrap(), "old2");
        }

        // 3. Rename
        {
            let src_dir = TempDir::new().unwrap();
            let dst_dir = TempDir::new().unwrap();
            let src = src_dir.path().join("a.txt");
            std::fs::write(&src, "new").unwrap();
            std::fs::write(dst_dir.path().join("a.txt"), "old").unwrap();
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<ConflictPromptRequest>();
            let responder = rt.spawn(async move {
                if let Some(req) = rx.recv().await {
                    let _ = req.reply.send((Resolution::Rename, false));
                }
            });
            let (outcome, copied) = rt.block_on(async {
                let job = engine.start_job("Copy".to_string(), crate::core::progress::OpKind::Copy).await;
                let res = run_copy_job_interactive(&engine, job, vec![src], dst_dir.path().to_path_buf(), Some(tx)).await;
                let _ = responder.await;
                res
            });
            assert!(matches!(outcome, TransferOutcome::Done));
            assert_eq!(copied.len(), 1);
            assert_eq!(std::fs::read_to_string(dst_dir.path().join("a.txt")).unwrap(), "old");
            assert_eq!(std::fs::read_to_string(&copied[0].1).unwrap(), "new");
        }

        // 4. Cancel
        {
            let src_dir = TempDir::new().unwrap();
            let dst_dir = TempDir::new().unwrap();
            let src = src_dir.path().join("a.txt");
            std::fs::write(&src, "new").unwrap();
            std::fs::write(dst_dir.path().join("a.txt"), "old").unwrap();
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<ConflictPromptRequest>();
            let responder = rt.spawn(async move {
                if let Some(req) = rx.recv().await {
                    let _ = req.reply.send((Resolution::Cancel, false));
                }
            });
            let (outcome, _) = rt.block_on(async {
                let job = engine.start_job("Copy".to_string(), crate::core::progress::OpKind::Copy).await;
                let res = run_copy_job_interactive(&engine, job, vec![src], dst_dir.path().to_path_buf(), Some(tx)).await;
                let _ = responder.await;
                res
            });
            assert!(matches!(outcome, TransferOutcome::Cancelled));
        }
    }
}
