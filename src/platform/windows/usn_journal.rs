//! NTFS USN Change Journal query and background drive name-index builder.

use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UsnJournalState {
    pub journal_id: u64,
    pub next_usn: i64,
}

/// Query the NTFS USN Change Journal metadata for `drive_letter` without requiring admin rights.
#[cfg(windows)]
pub fn query_usn_journal(drive_letter: char) -> Option<UsnJournalState> {
    use windows::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::IO::DeviceIoControl;
    use windows::Win32::System::Ioctl::{FSCTL_QUERY_USN_JOURNAL, USN_JOURNAL_DATA_V0};
    use windows::core::PCWSTR;

    let dl = drive_letter.to_ascii_uppercase();
    if !dl.is_ascii_alphabetic() {
        return None;
    }
    let vol_path = format!("\\\\.\\{dl}:");
    let wide: Vec<u16> = vol_path.encode_utf16().chain(std::iter::once(0)).collect();

    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            Default::default(),
            None,
        )
    }
    .ok()?;
    if handle == INVALID_HANDLE_VALUE {
        return None;
    }

    let mut data = USN_JOURNAL_DATA_V0::default();
    let mut returned: u32 = 0;
    let ok = unsafe {
        DeviceIoControl(
            handle,
            FSCTL_QUERY_USN_JOURNAL,
            None,
            0,
            Some(&mut data as *mut _ as *mut core::ffi::c_void),
            std::mem::size_of::<USN_JOURNAL_DATA_V0>() as u32,
            Some(&mut returned),
            None,
        )
    };
    unsafe {
        let _ = CloseHandle(handle);
    }
    if ok.is_ok() {
        Some(UsnJournalState {
            journal_id: data.UsnJournalID,
            next_usn: data.NextUsn,
        })
    } else {
        None
    }
}

#[cfg(not(windows))]
pub fn query_usn_journal(_drive_letter: char) -> Option<UsnJournalState> {
    None
}

/// Walk `root` on a background thread (skipping rotational HDDs unless `include_rotational` is true)
/// and populate `GlobalNameIndex`, persisting to disk on completion.
pub fn index_drive_background(root: PathBuf, include_rotational: bool) {
    std::thread::Builder::new()
        .name("files-name-index".to_string())
        .spawn(move || {
            if !root.exists() {
                return;
            }
            if !include_rotational
                && crate::platform::windows::drive_service::is_rotational_drive(&root)
            {
                return;
            }
            let guard = crate::core::perf::cancellable_load::CancelGuard::new();
            let token = guard.token();
            let mut local_idx = crate::domain::name_index::GlobalNameIndex::new();
            let root_str = root.to_string_lossy().into_owned();
            let root_id = local_idx.push_entry(u32::MAX, &root_str, true);

            let mut stack: Vec<(PathBuf, u32, u32)> = vec![(root.clone(), root_id, 0)];
            while let Some((dir, parent_id, depth)) = stack.pop() {
                if depth > 48 {
                    continue;
                }
                #[cfg(windows)]
                let Ok(entries) =
                    crate::platform::windows::fast_list::fast_list_directory(&dir, &token)
                else {
                    continue;
                };
                #[cfg(not(windows))]
                let entries: Vec<crate::platform::windows::fast_list::FastDirEntry> = {
                    let _ = &token;
                    let Ok(rd) = std::fs::read_dir(&dir) else {
                        continue;
                    };
                    rd.filter_map(|e| e.ok())
                        .map(|e| {
                            let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
                            crate::platform::windows::fast_list::FastDirEntry {
                                name: e.file_name().to_string_lossy().into_owned(),
                                file_type: if is_dir {
                                    crate::storage::storage::FileType::Directory
                                } else {
                                    crate::storage::storage::FileType::File
                                },
                                size: 0,
                                modified: None,
                                created: None,
                                attributes: 0,
                            }
                        })
                        .collect()
                };

                for fe in entries {
                    let is_dir = matches!(fe.file_type, crate::storage::storage::FileType::Directory);
                    let id = local_idx.push_entry(parent_id, &fe.name, is_dir);
                    if is_dir && !crate::domain::name_index::should_skip_dir_name(&fe.name) {
                        stack.push((dir.join(&fe.name), id, depth + 1));
                    }
                }
            }
            local_idx.mark_ready();
            if let Ok(mut global) = crate::domain::name_index::global_name_index().write() {
                if global.entry_count() == 0 {
                    *global = local_idx;
                } else {
                    global.merge_from(&local_idx);
                }
                let cache_path = crate::domain::name_index::default_index_cache_path();
                let _ = global.save_to_disk(&cache_path);
            }
        })
        .ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_query_usn_journal_smoke() {
        let _ = query_usn_journal('C');
        assert!(query_usn_journal('1').is_none());
    }
}
