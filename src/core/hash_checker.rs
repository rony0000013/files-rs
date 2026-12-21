//! `hash-checker`-style single-pass multi-digest file verifier.
//!
//! Computes `SHA-256`, `SHA-512`, `BLAKE3`, `MD5`, and `CRC32` simultaneously in a
//! single 256 KB buffered streaming pass with cooperative cancellation.

use anyhow::{anyhow, Context, Result};
use sha2::{Digest, Sha256, Sha512};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HashReport {
    pub path: PathBuf,
    pub file_size: u64,
    pub sha256: String,
    pub sha512: String,
    pub blake3: String,
    pub md5: String,
    pub crc32: String,
    pub elapsed_ms: u64,
}

fn to_hex(bytes: &[u8]) -> String {
    const LUT: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(LUT[(b >> 4) as usize] as char);
        out.push(LUT[(b & 0x0F) as usize] as char);
    }
    out
}

/// Stream `path` once and compute SHA-256, SHA-512, BLAKE3, MD5, and CRC32.
pub fn compute_all_hashes(path: &Path, cancel: &AtomicBool) -> Result<HashReport> {
    let t0 = Instant::now();
    let mut file =
        std::fs::File::open(path).with_context(|| format!("Failed to open {}", path.display()))?;
    let file_size = file.metadata().map(|m| m.len()).unwrap_or(0);

    let mut sha256 = Sha256::new();
    let mut sha512 = Sha512::new();
    let mut blake3 = blake3::Hasher::new();
    let mut md5 = md5::Md5::new();
    let mut crc32 = crc32fast::Hasher::new();

    let mut buf = vec![0u8; 256 * 1024];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(anyhow!("Checksum calculation cancelled"));
        }
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        let slice = &buf[..n];
        sha256.update(slice);
        sha512.update(slice);
        blake3.update(slice);
        md5.update(slice);
        crc32.update(slice);
    }

    Ok(HashReport {
        path: path.to_path_buf(),
        file_size,
        sha256: to_hex(&sha256.finalize()),
        sha512: to_hex(&sha512.finalize()),
        blake3: blake3.finalize().to_hex().to_string(),
        md5: to_hex(&md5.finalize()),
        crc32: format!("{:08x}", crc32.finalize()),
        elapsed_ms: t0.elapsed().as_millis() as u64,
    })
}

/// Compare a user-supplied expected checksum (case-insensitive, trimmed) against all digests.
pub fn matches_expected(report: &HashReport, expected: &str) -> Option<&'static str> {
    let needle = expected.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return None;
    }
    if report.sha256 == needle {
        Some("SHA-256")
    } else if report.sha512 == needle {
        Some("SHA-512")
    } else if report.blake3 == needle {
        Some("BLAKE3")
    } else if report.md5 == needle {
        Some("MD5")
    } else if report.crc32 == needle {
        Some("CRC32")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compute_all_hashes_known_vectors() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("hello.txt");
        std::fs::write(&p, b"hello world").unwrap();
        let cancel = AtomicBool::new(false);
        let r = compute_all_hashes(&p, &cancel).unwrap();
        assert_eq!(r.file_size, 11);
        assert_eq!(
            r.sha256,
            "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9"
        );
        assert_eq!(r.md5, "5eb63bbbe01eeed093cb22bb8f5acdc3");
        assert_eq!(r.crc32, "0d4a1185");
        assert_eq!(
            matches_expected(&r, "B94D27B9934D3E08A52E52D7DA7DABFAC484EFE37A5380EE9088F7ACE2EFCDE9"),
            Some("SHA-256")
        );
        assert_eq!(matches_expected(&r, "deadbeef"), None);
    }
}
