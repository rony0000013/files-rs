//! Fast Windows directory enumeration via `FindFirstFileExW` + `FindExInfoBasic` +
//! `FIND_FIRST_EX_LARGE_FETCH`, avoiding extra per-entry `stat()` syscalls.

use crate::core::perf::cancellable_load::CancellationToken;
use crate::storage::storage::FileType;
use std::path::Path;
use std::time::SystemTime;

#[derive(Debug, Clone)]
pub struct FastDirEntry {
    pub name: String,
    pub file_type: FileType,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub created: Option<SystemTime>,
    pub attributes: u32,
}

/// Convert a Windows `FILETIME` (100-ns intervals since 1601-01-01) to `SystemTime`.
#[cfg(windows)]
#[inline]
pub fn filetime_to_system_time(ft: windows::Win32::Foundation::FILETIME) -> Option<SystemTime> {
    let ticks = ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64);
    const EPOCH_DIFF_TICKS: u64 = 116_444_736_000_000_000;
    if ticks <= EPOCH_DIFF_TICKS {
        return None;
    }
    let since_unix_100ns = ticks - EPOCH_DIFF_TICKS;
    let secs = since_unix_100ns / 10_000_000;
    let nanos = ((since_unix_100ns % 10_000_000) * 100) as u32;
    Some(std::time::UNIX_EPOCH + std::time::Duration::new(secs, nanos))
}

#[cfg(windows)]
#[inline]
fn hresult_to_io_error(hr: windows::core::HRESULT) -> std::io::Error {
    let raw = hr.0 as u32;
    let win32 = if (raw >> 16) == 0x8007 {
        (raw & 0xFFFF) as i32
    } else {
        hr.0
    };
    std::io::Error::from_raw_os_error(win32)
}

#[cfg(windows)]
pub fn fast_list_directory(dir: &Path, cancel: &CancellationToken) -> std::io::Result<Vec<FastDirEntry>> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Foundation::{ERROR_NO_MORE_FILES, HANDLE};
    use windows::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FIND_FIRST_EX_LARGE_FETCH,
        FindClose, FindExInfoBasic, FindExSearchNameMatch, FindFirstFileExW, FindNextFileW,
        WIN32_FIND_DATAW,
    };
    use windows::Win32::System::SystemServices::{
        IO_REPARSE_TAG_MOUNT_POINT, IO_REPARSE_TAG_SYMLINK,
    };
    use windows::core::PCWSTR;

    struct FindHandleGuard(HANDLE);
    impl Drop for FindHandleGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = FindClose(self.0);
            }
        }
    }

    let raw = dir.to_string_lossy();
    let trimmed = raw.trim_end_matches(['\\', '/']);
    let base = if trimmed.len() == 2 && trimmed.as_bytes()[1] == b':' {
        format!("{trimmed}\\")
    } else if trimmed.is_empty() && raw.starts_with('\\') {
        raw.into_owned()
    } else {
        trimmed.to_string()
    };

    let pattern = if base.ends_with('\\') {
        format!("{base}*")
    } else {
        format!("{base}\\*")
    };
    let search_pattern = if pattern.len() > 240
        && !pattern.starts_with(r"\\?\")
        && !pattern.starts_with(r"\\")
    {
        format!(r"\\?\{pattern}")
    } else {
        pattern
    };

    let wide: Vec<u16> = OsStr::new(&search_pattern)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let mut data = WIN32_FIND_DATAW::default();
    let handle = unsafe {
        FindFirstFileExW(
            PCWSTR(wide.as_ptr()),
            FindExInfoBasic,
            &mut data as *mut _ as *mut core::ffi::c_void,
            FindExSearchNameMatch,
            None,
            FIND_FIRST_EX_LARGE_FETCH,
        )
    }
    .map_err(|e| hresult_to_io_error(e.code()))?;

    let _guard = FindHandleGuard(handle);
    let mut entries = Vec::with_capacity(128);
    let mut count = 0usize;

    loop {
        if count.is_multiple_of(256) && cancel.is_cancelled() {
            break;
        }
        count += 1;

        let nul_pos = data
            .cFileName
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(data.cFileName.len());
        let name_slice = &data.cFileName[..nul_pos];
        let is_dot = name_slice == [b'.' as u16] || name_slice == [b'.' as u16, b'.' as u16];

        if !is_dot && !name_slice.is_empty() {
            let name = String::from_utf16_lossy(name_slice);
            let attrs = data.dwFileAttributes;
            let is_reparse = (attrs & FILE_ATTRIBUTE_REPARSE_POINT.0) != 0;
            let is_symlink_or_junction = is_reparse
                && (data.dwReserved0 == IO_REPARSE_TAG_SYMLINK
                    || data.dwReserved0 == IO_REPARSE_TAG_MOUNT_POINT);
            let file_type = if is_symlink_or_junction {
                FileType::Symlink
            } else if (attrs & FILE_ATTRIBUTE_DIRECTORY.0) != 0 {
                FileType::Directory
            } else {
                FileType::File
            };
            let size = ((data.nFileSizeHigh as u64) << 32) | (data.nFileSizeLow as u64);
            let modified = filetime_to_system_time(data.ftLastWriteTime);
            let created = filetime_to_system_time(data.ftCreationTime);

            entries.push(FastDirEntry {
                name,
                file_type,
                size,
                modified,
                created,
                attributes: attrs,
            });
        }

        if let Err(e) = unsafe { FindNextFileW(handle, &mut data) } {
            if e.code() == ERROR_NO_MORE_FILES.to_hresult() {
                break;
            }
            return Err(hresult_to_io_error(e.code()));
        }
    }

    Ok(entries)
}

#[cfg(not(windows))]
pub fn fast_list_directory(_dir: &Path, _cancel: &CancellationToken) -> std::io::Result<Vec<FastDirEntry>> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "Windows only",
    ))
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::core::perf::cancellable_load::CancelGuard;
    use tempfile::TempDir;

    #[test]
    fn test_filetime_to_system_time_roundtrip() {
        // 2020-01-01T00:00:00Z = 1577836800s after Unix epoch
        const EPOCH_DIFF_TICKS: u64 = 116_444_736_000_000_000;
        let unix_secs: u64 = 1_577_836_800;
        let ticks = EPOCH_DIFF_TICKS + unix_secs * 10_000_000;
        let ft = windows::Win32::Foundation::FILETIME {
            dwLowDateTime: ticks as u32,
            dwHighDateTime: (ticks >> 32) as u32,
        };
        let st = filetime_to_system_time(ft).unwrap();
        let dur = st.duration_since(std::time::UNIX_EPOCH).unwrap();
        assert_eq!(dur.as_secs(), unix_secs);
    }

    #[test]
    fn test_fast_list_directory_lists_files_and_dirs() {
        let dir = TempDir::new().unwrap();
        std::fs::write(dir.path().join("alpha.txt"), b"hello").unwrap();
        std::fs::create_dir(dir.path().join("subdir")).unwrap();

        let guard = CancelGuard::new();
        let token = guard.token();
        let entries = fast_list_directory(dir.path(), &token).unwrap();

        assert_eq!(entries.len(), 2);
        let alpha = entries.iter().find(|e| e.name == "alpha.txt").unwrap();
        assert_eq!(alpha.file_type, FileType::File);
        assert_eq!(alpha.size, 5);
        assert!(alpha.modified.is_some());

        let sub = entries.iter().find(|e| e.name == "subdir").unwrap();
        assert_eq!(sub.file_type, FileType::Directory);
    }
}
