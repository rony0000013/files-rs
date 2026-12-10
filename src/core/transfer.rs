//! Byte-level file transfer engine (copy / move / delete) with progress,
//! speed, ETA, pause/resume, and cancellation. Workers run on async tasks and
//! report into `ProgressEngine`; the StatusCenter renders jobs live.

use crate::core::progress::ProgressEngine;
use anyhow::Context;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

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

/// Chunk size for streaming copies (256 KiB keeps UI updates smooth).
const CHUNK: usize = 256 * 1024;
/// Minimum interval between progress broadcasts (ms) — avoids render storms.
const REPORT_MS: u128 = 150;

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
    last_report: Instant,
    file: String,
}

impl<'a> Reporter<'a> {
    async fn tick(&mut self, bytes: u64) {
        self.done_bytes += bytes;
        let now = Instant::now();
        if now.duration_since(self.last_report).as_millis() >= REPORT_MS {
            self.last_report = now;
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
    if e.kind() == std::io::ErrorKind::CrossesDevices {
        return true;
    }
    #[cfg(windows)]
    {
        if e.raw_os_error() == Some(17) {
            return true;
        }
    }
    false
}

/// Stream-copy one file with progress, pause/resume, cancellation, and cleanup on failure.
async fn copy_file(
    src: &Path,
    dst: &Path,
    engine: &ProgressEngine,
    job: uuid::Uuid,
    rep: &mut Reporter<'_>,
    buf: &mut [u8],
) -> anyhow::Result<()> {
    if let Some(parent) = dst.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .with_context(|| format!("create dir {}", parent.display()))?;
    }
    let mut rd = tokio::fs::File::open(src)
        .await
        .with_context(|| format!("open {}", src.display()))?;
    let mut wr = tokio::fs::File::create(dst)
        .await
        .with_context(|| format!("create {}", dst.display()))?;
    let res: anyhow::Result<()> = async {
        loop {
            if wait_if_paused(engine, job).await {
                anyhow::bail!("cancelled");
            }
            let n = rd.read(buf).await?;
            if n == 0 {
                break;
            }
            wr.write_all(&buf[..n]).await?;
            rep.tick(n as u64).await;
        }
        wr.flush().await?;
        Ok(())
    }
    .await;
    drop(wr);
    if res.is_err() {
        let _ = tokio::fs::remove_file(dst).await;
    }
    res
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

/// Iterative deep copy (explicit stack — no recursion, no boxing).
async fn copy_tree_stack(
    roots: Vec<(PathBuf, PathBuf)>,
    engine: &ProgressEngine,
    job: uuid::Uuid,
    rep: &mut Reporter<'_>,
    errors: &mut Vec<String>,
) {
    let mut stack = roots;
    let mut buf = vec![0u8; CHUNK];
    while let Some((src, dst)) = stack.pop() {
        if wait_if_paused(engine, job).await {
            return;
        }
        let md = match tokio::fs::symlink_metadata(&src).await {
            Ok(md) => md,
            Err(e) => {
                errors.push(format!("stat {}: {}", src.display(), e));
                continue;
            }
        };
        if md.file_type().is_symlink() {
            let dst = unique_dest(dst);
            if let Some(parent) = dst.parent()
                && let Err(e) = tokio::fs::create_dir_all(parent).await {
                    errors.push(format!("create dir {}: {}", parent.display(), e));
                    continue;
                }
            if let Err(e) = replicate_symlink(&src, &dst) {
                errors.push(format!("symlink {}: {}", src.display(), e));
            }
            rep.file_done().await;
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
            if let Err(e) = tokio::fs::create_dir_all(&dst).await {
                errors.push(format!("create dir {}: {}", dst.display(), e));
                continue;
            }
            let Ok(mut rd) = tokio::fs::read_dir(&src).await else {
                errors.push(format!("cannot list {}", src.display()));
                continue;
            };
            while let Ok(Some(e)) = rd.next_entry().await {
                stack.push((e.path(), dst.join(e.file_name())));
            }
        } else if md.is_file() {
            rep.file = src
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let dst = unique_dest(dst);
            match copy_file(&src, &dst, engine, job, rep, &mut buf).await {
                Ok(_) => {}
                Err(e) if e.to_string() == "cancelled" => return,
                Err(e) => errors.push(format!("{}: {:#}", src.display(), e)),
            }
            rep.file_done().await;
        }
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
    for src in &sources {
        if wait_if_paused(engine, job).await {
            return (TransferOutcome::Cancelled, copied);
        }
        let name = src
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "item".to_string());
        let dst = unique_dest(dest_dir.join(&name));
        let err_before = errors.len();
        copy_tree_stack(
            vec![(src.clone(), dst.clone())],
            engine,
            job,
            &mut rep,
            &mut errors,
        )
        .await;
        if cancelled(engine, job) {
            return (TransferOutcome::Cancelled, copied);
        }
        if errors.len() == err_before && dst.symlink_metadata().is_ok() {
            copied.push((src.clone(), dst));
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
                copy_tree_stack(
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
        let r = if use_trash {
            trash::delete(p).map_err(|e| anyhow::anyhow!("{e}"))
        } else {
            match std::fs::symlink_metadata(p) {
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
            }
        };
        match r {
            Ok(()) if use_trash => trashed.push(p.clone()),
            Ok(()) => {}
            Err(e) => errors.push(format!("{}: {:#}", p.display(), e)),
        }
        done += 1;
        engine
            .report_with_items(job, done, total, done, total, &name)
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
}
