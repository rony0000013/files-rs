//! Single-folder Portable Mode (`portable.flag`).
//!
//! When a `portable.flag` file sits alongside the executable, `files-rs` keeps
//! its configuration, databases, themes, and AI models inside `<exe_dir>/config`
//! and `<exe_dir>/data` instead of the OS user profile directories.

use std::path::{Path, PathBuf};

pub const PORTABLE_FLAG_FILENAME: &str = "portable.flag";

/// Return `Some(exe_dir)` if `portable.flag` exists inside `exe_dir`.
pub fn detect_portable_root_in(exe_dir: &Path) -> Option<PathBuf> {
    if exe_dir.join(PORTABLE_FLAG_FILENAME).is_file() {
        Some(exe_dir.to_path_buf())
    } else {
        None
    }
}

/// Return the portable root directory when `portable.flag` sits beside the current executable.
pub fn portable_root() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    detect_portable_root_in(dir)
}

/// Returns `true` when running in single-folder portable mode.
pub fn is_portable_mode() -> bool {
    portable_root().is_some()
}

/// Resolve the config directory (`<portable_root>/config` when portable, otherwise `fallback`).
pub fn resolve_config_dir(fallback: PathBuf) -> PathBuf {
    portable_root()
        .map(|root| root.join("config"))
        .unwrap_or(fallback)
}

/// Resolve the data directory (`<portable_root>/data` when portable, otherwise `fallback`).
pub fn resolve_data_dir(fallback: PathBuf) -> PathBuf {
    portable_root()
        .map(|root| root.join("data"))
        .unwrap_or(fallback)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_detect_portable_root_absent_and_present() {
        let dir = std::env::temp_dir().join(format!("files_rs_portable_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        assert!(detect_portable_root_in(&dir).is_none());

        std::fs::write(dir.join(PORTABLE_FLAG_FILENAME), b"").unwrap();
        assert_eq!(detect_portable_root_in(&dir), Some(dir.clone()));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_resolve_dirs_uses_fallback_when_not_portable() {
        let fb = PathBuf::from("fallback_dir");
        // Test runner binary does not sit next to `portable.flag`.
        assert_eq!(resolve_config_dir(fb.clone()), fb);
        assert_eq!(resolve_data_dir(fb.clone()), fb);
    }
}
