//! 3-Stage Duplicate File Finder:
//! 1. Group regular files by exact byte size (skipping symlinks & noisy directories).
//! 2. Fingerprint candidate buckets via CRC32 over first 4 KiB + last 4 KiB.
//! 3. Confirm exact byte-for-byte equality in 64 KiB streaming chunks (zero false positives).

use crate::core::perf::cancellable_load::CancellationToken;
use crate::domain::name_index::should_skip_dir_name;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateGroup {
    pub size: u64,
    pub paths: Vec<PathBuf>,
}

impl DuplicateGroup {
    pub fn reclaimable_bytes(&self) -> u64 {
        self.size.saturating_mul(self.paths.len().saturating_sub(1) as u64)
    }
}

#[derive(Debug, Clone, Default)]
pub struct DuplicateReport {
    pub groups: Vec<DuplicateGroup>,
    pub total_files_scanned: usize,
    pub total_reclaimable_bytes: u64,
}

fn partial_fingerprint(path: &Path, size: u64) -> Option<u64> {
    const SAMPLE: usize = 4096;
    let mut file = File::open(path).ok()?;
    let mut buf = [0u8; SAMPLE];
    let mut crc = flate2::Crc::new();

    let n1 = file.read(&mut buf).ok()?;
    crc.update(&buf[..n1]);
    let head_crc = crc.sum() as u64;

    if size <= SAMPLE as u64 {
        return Some((head_crc << 32) | head_crc);
    }

    let tail_start = size.saturating_sub(SAMPLE as u64);
    file.seek(SeekFrom::Start(tail_start)).ok()?;
    let n2 = file.read(&mut buf).ok()?;
    let mut tail_crc_calc = flate2::Crc::new();
    tail_crc_calc.update(&buf[..n2]);
    let tail_crc = tail_crc_calc.sum() as u64;

    Some((head_crc << 32) | tail_crc)
}

fn files_identical(a: &Path, b: &Path) -> bool {
    let (Ok(mut fa), Ok(mut fb)) = (File::open(a), File::open(b)) else {
        return false;
    };
    let mut ba = vec![0u8; 64 * 1024];
    let mut bb = vec![0u8; 64 * 1024];
    loop {
        let Ok(na) = fa.read(&mut ba) else {
            return false;
        };
        let Ok(nb) = fb.read(&mut bb) else {
            return false;
        };
        if na != nb || ba[..na] != bb[..nb] {
            return false;
        }
        if na == 0 {
            return true;
        }
    }
}

pub fn find_duplicates(
    roots: &[PathBuf],
    min_size: u64,
    cancel: &CancellationToken,
) -> DuplicateReport {
    let threshold = min_size.max(1);
    let mut by_size: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    let mut total_files_scanned = 0usize;

    let mut stack: Vec<PathBuf> = roots.to_vec();
    while let Some(dir) = stack.pop() {
        if cancel.is_cancelled() {
            return DuplicateReport::default();
        }
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            if cancel.is_cancelled() {
                return DuplicateReport::default();
            }
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            let path = entry.path();
            if ft.is_dir() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if !should_skip_dir_name(&name) {
                    stack.push(path);
                }
            } else if ft.is_file()
                && let Ok(md) = entry.metadata()
            {
                let sz = md.len();
                total_files_scanned += 1;
                if sz >= threshold {
                    by_size.entry(sz).or_default().push(path);
                }
            }
        }
    }

    let mut groups = Vec::new();
    for (size, candidates) in by_size {
        if candidates.len() < 2 {
            continue;
        }
        if cancel.is_cancelled() {
            return DuplicateReport::default();
        }
        let mut by_fp: HashMap<u64, Vec<PathBuf>> = HashMap::new();
        for p in candidates {
            if let Some(fp) = partial_fingerprint(&p, size) {
                by_fp.entry(fp).or_default().push(p);
            }
        }
        for (_, fp_bucket) in by_fp {
            if fp_bucket.len() < 2 {
                continue;
            }
            let mut classes: Vec<Vec<PathBuf>> = Vec::new();
            for p in fp_bucket {
                if cancel.is_cancelled() {
                    return DuplicateReport::default();
                }
                if let Some(cls) = classes.iter_mut().find(|c| files_identical(&c[0], &p)) {
                    cls.push(p);
                } else {
                    classes.push(vec![p]);
                }
            }
            for cls in classes {
                if cls.len() >= 2 {
                    groups.push(DuplicateGroup { size, paths: cls });
                }
            }
        }
    }

    groups.sort_unstable_by_key(|g| std::cmp::Reverse(g.reclaimable_bytes()));
    let total_reclaimable_bytes = groups.iter().map(|g| g.reclaimable_bytes()).sum();
    DuplicateReport {
        groups,
        total_files_scanned,
        total_reclaimable_bytes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::perf::cancellable_load::CancelGuard;
    use tempfile::TempDir;

    #[test]
    fn test_find_duplicates_identifies_exact_dupes_and_rejects_same_size_diff_content() {
        let dir = TempDir::new().unwrap();
        let a1 = dir.path().join("a1.bin");
        let a2 = dir.path().join("a2.bin");
        let diff = dir.path().join("diff.bin");
        std::fs::write(&a1, b"identical-payload-12345").unwrap();
        std::fs::write(&a2, b"identical-payload-12345").unwrap();
        std::fs::write(&diff, b"different-payload-12345").unwrap();

        let guard = CancelGuard::new();
        let report = find_duplicates(&[dir.path().to_path_buf()], 1, &guard.token());

        assert_eq!(report.groups.len(), 1);
        assert_eq!(report.groups[0].paths.len(), 2);
        assert!(report.groups[0].paths.contains(&a1));
        assert!(report.groups[0].paths.contains(&a2));
        assert!(!report.groups[0].paths.contains(&diff));
        assert_eq!(report.total_reclaimable_bytes, 23);
    }

    #[test]
    fn test_find_duplicates_respects_cancellation() {
        let dir = TempDir::new().unwrap();
        std::fs::write(dir.path().join("x.txt"), b"hello").unwrap();
        std::fs::write(dir.path().join("y.txt"), b"hello").unwrap();

        let guard = CancelGuard::new();
        let token = guard.token();
        guard.reset();
        let report = find_duplicates(&[dir.path().to_path_buf()], 1, &token);
        assert!(report.groups.is_empty());
    }
}
