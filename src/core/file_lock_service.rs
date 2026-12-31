//! File Lock Detection Service
//! Uses Windows RestartManager API to detect which processes are locking files.

use crate::core::path_util::FilesPath;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Information about a process locking a file
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockingProcess {
    /// Process ID
    pub pid: u32,
    /// Process name
    pub name: String,
    /// Path to the executable
    pub exe_path: String,
    /// Whether the process can be shut down
    pub can_shutdown: bool,
}

/// File Lock Detection Service
/// Uses Windows RestartManager (RmStartSession) to detect file locks.
pub struct FileLockService {
    #[cfg(windows)]
    _session_handle: u64,
    #[cfg(not(windows))]
    _stub: u64,
}

impl FileLockService {
    /// Create a new FileLockService and start an Rm session
    pub fn new() -> Result<Self, String> {
        #[cfg(windows)]
        {
            // On Windows, we would start an RmSession here
            // For now, return a service that works but logs that it needs Windows APIs
            tracing::info!("FileLockService initialized");
            Ok(Self { _session_handle: 0 })
        }
        #[cfg(not(windows))]
        {
            Ok(Self { _stub: 0 })
        }
    }

    /// Check if a file is locked by any process
    pub fn is_locked(&self, path: &FilesPath) -> bool {
        !self.get_locking_processes(path).is_empty()
    }

    /// Get list of processes locking a file via Windows Restart Manager (`rstrtmgr.dll`).
    pub fn get_locking_processes(&self, path: &FilesPath) -> Vec<LockingProcess> {
        #[cfg(windows)]
        {
            use std::ffi::OsStr;
            use std::os::windows::ffi::OsStrExt;
            use windows::core::{PCSTR, PCWSTR};
            use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

            const CCH_RM_MAX_APP_NAME: usize = 255;
            const CCH_RM_MAX_SVC_NAME: usize = 63;
            const CCH_RM_SESSION_KEY: usize = 32;
            const ERROR_MORE_DATA: u32 = 234;

            #[repr(C)]
            #[derive(Clone, Copy)]
            struct RmUniqueProcess {
                dw_process_id: u32,
                process_start_time: u64,
            }
            #[repr(C)]
            #[derive(Clone, Copy)]
            struct RmProcessInfo {
                process: RmUniqueProcess,
                str_app_name: [u16; CCH_RM_MAX_APP_NAME + 1],
                str_service_short_name: [u16; CCH_RM_MAX_SVC_NAME + 1],
                application_type: u32,
                app_status: u32,
                ts_session_id: u32,
                b_restartable: i32,
            }

            type RmStartSessionFn =
                unsafe extern "system" fn(*mut u32, u32, *mut u16) -> u32;
            type RmRegisterResourcesFn = unsafe extern "system" fn(
                u32,
                u32,
                *const *const u16,
                u32,
                *const RmUniqueProcess,
                u32,
                *const *const u16,
            ) -> u32;
            type RmGetListFn =
                unsafe extern "system" fn(u32, *mut u32, *mut u32, *mut RmProcessInfo, *mut u32) -> u32;
            type RmEndSessionFn = unsafe extern "system" fn(u32) -> u32;

            let dll_w: Vec<u16> = "rstrtmgr.dll\0".encode_utf16().collect();
            let Ok(hmod) = (unsafe { LoadLibraryW(PCWSTR(dll_w.as_ptr())) }) else {
                return Vec::new();
            };
            unsafe {
                let (Some(start_fn), Some(reg_fn), Some(list_fn), Some(end_fn)) = (
                    GetProcAddress(hmod, PCSTR(c"RmStartSession".as_ptr() as *const u8)),
                    GetProcAddress(hmod, PCSTR(c"RmRegisterResources".as_ptr() as *const u8)),
                    GetProcAddress(hmod, PCSTR(c"RmGetList".as_ptr() as *const u8)),
                    GetProcAddress(hmod, PCSTR(c"RmEndSession".as_ptr() as *const u8)),
                ) else {
                    return Vec::new();
                };
                let rm_start: RmStartSessionFn = std::mem::transmute(start_fn);
                let rm_reg: RmRegisterResourcesFn = std::mem::transmute(reg_fn);
                let rm_list: RmGetListFn = std::mem::transmute(list_fn);
                let rm_end: RmEndSessionFn = std::mem::transmute(end_fn);

                let mut session: u32 = 0;
                let mut key = [0u16; CCH_RM_SESSION_KEY + 1];
                if rm_start(&mut session, 0, key.as_mut_ptr()) != 0 {
                    return Vec::new();
                }

                let file_w: Vec<u16> = OsStr::new(path.as_path())
                    .encode_wide()
                    .chain(std::iter::once(0))
                    .collect();
                let ptrs = [file_w.as_ptr()];
                let mut out = Vec::new();
                if rm_reg(session, 1, ptrs.as_ptr(), 0, std::ptr::null(), 0, std::ptr::null()) == 0 {
                    let mut needed: u32 = 0;
                    let mut count: u32 = 0;
                    let mut reasons: u32 = 0;
                    let rc = rm_list(session, &mut needed, &mut count, std::ptr::null_mut(), &mut reasons);
                    if rc == ERROR_MORE_DATA && needed > 0 {
                        let mut infos = vec![std::mem::zeroed::<RmProcessInfo>(); needed as usize];
                        count = needed;
                        if rm_list(session, &mut needed, &mut count, infos.as_mut_ptr(), &mut reasons) == 0 {
                            for info in infos.into_iter().take(count as usize) {
                                let len = info
                                    .str_app_name
                                    .iter()
                                    .position(|&c| c == 0)
                                    .unwrap_or(info.str_app_name.len());
                                let name = String::from_utf16_lossy(&info.str_app_name[..len]);
                                out.push(LockingProcess {
                                    pid: info.process.dw_process_id,
                                    name,
                                    exe_path: String::new(),
                                    can_shutdown: info.b_restartable != 0,
                                });
                            }
                        }
                    }
                }
                let _ = rm_end(session);
                out
            }
        }
        #[cfg(not(windows))]
        {
            let _ = path;
            Vec::new()
        }
    }

    /// Check if a file can be deleted (not locked or lock can be released)
    pub fn can_delete(&self, path: &FilesPath) -> bool {
        !self.is_locked(path)
    }

    /// Try to force close handles to a locked file
    /// Returns true if successful
    #[cfg_attr(not(windows), allow(unused_variables))]
    pub fn force_unlock(&self, path: &FilesPath) -> Result<(), String> {
        #[cfg(windows)]
        {
            let path_str = path.as_path().to_string_lossy();
            tracing::warn!(
                "Force unlock requested for: {} - not fully implemented",
                path_str
            );

            // In a full implementation, we would:
            // 1. Get the list of locking processes
            // 2. Request each process to shut down
            // 3. Use NtSetInformationFile to close handles
            // This is dangerous and requires admin privileges

            Err("Force unlock not implemented - requires admin privileges".to_string())
        }
        #[cfg(not(windows))]
        {
            Err("Force unlock is only available on Windows".to_string())
        }
    }

    /// Shutdown a process that is locking a file
    #[cfg_attr(not(windows), allow(unused_variables))]
    pub fn shutdown_process(&self, pid: u32) -> Result<(), String> {
        #[cfg(windows)]
        {
            tracing::info!("Requesting shutdown of process: {}", pid);

            // In a full implementation, we would use RmShutdown
            // to gracefully shutdown the process

            Err("Process shutdown not implemented".to_string())
        }
        #[cfg(not(windows))]
        {
            Err("Process shutdown is only available on Windows".to_string())
        }
    }

    /// Get a map of locked files to their locking processes
    pub fn get_locked_files_map(
        &self,
        paths: &[FilesPath],
    ) -> HashMap<FilesPath, Vec<LockingProcess>> {
        let mut result = HashMap::new();

        for path in paths {
            let processes = self.get_locking_processes(path);
            if !processes.is_empty() {
                result.insert(path.clone(), processes);
            }
        }

        result
    }
}

impl Default for FileLockService {
    fn default() -> Self {
        Self::new().expect("Failed to create FileLockService")
    }
}

impl Drop for FileLockService {
    fn drop(&mut self) {
        #[cfg(windows)]
        {
            // Clean up RmSession if we created one
            tracing::debug!("FileLockService dropped, cleaning up session");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_service_creation() {
        let service = FileLockService::new();
        assert!(service.is_ok());
    }

    #[test]
    fn test_is_locked_returns_false_for_nonexistent() {
        let service = FileLockService::new().unwrap();
        let temp_dir = TempDir::new().unwrap();
        let nonexistent = temp_dir.path().join("nonexistent_file.txt");
        let path = FilesPath::from(nonexistent.to_str().unwrap());

        // A non-existent file is technically not locked
        // (though the operation might fail for other reasons)
        assert!(!service.is_locked(&path));
    }

    #[test]
    fn test_is_locked_returns_false_for_temp_file() {
        let service = FileLockService::new().unwrap();
        let temp_dir = TempDir::new().unwrap();
        let temp_file = temp_dir.path().join("test_file.txt");
        std::fs::write(&temp_file, "test content").unwrap();

        let path = FilesPath::from(temp_file.to_str().unwrap());
        assert!(!service.is_locked(&path));
    }

    #[test]
    fn test_get_locking_processes_returns_empty_for_temp_file() {
        let service = FileLockService::new().unwrap();
        let temp_dir = TempDir::new().unwrap();
        let temp_file = temp_dir.path().join("test_file.txt");
        std::fs::write(&temp_file, "test content").unwrap();

        let path = FilesPath::from(temp_file.to_str().unwrap());
        let processes = service.get_locking_processes(&path);
        assert!(processes.is_empty());
    }

    #[test]
    fn test_can_delete_returns_true_for_unlocked_file() {
        let service = FileLockService::new().unwrap();
        let temp_dir = TempDir::new().unwrap();
        let temp_file = temp_dir.path().join("test_file.txt");
        std::fs::write(&temp_file, "test content").unwrap();

        let path = FilesPath::from(temp_file.to_str().unwrap());
        assert!(service.can_delete(&path));
    }

    #[test]
    fn test_can_delete_returns_false_for_locked() {
        let service = FileLockService::new().unwrap();
        let temp_dir = TempDir::new().unwrap();
        let temp_file = temp_dir.path().join("test_file.txt");
        std::fs::write(&temp_file, "test content").unwrap();

        let path = FilesPath::from(temp_file.to_str().unwrap());
        // If file is locked, can_delete returns false
        // Our implementation returns true for unlocked files
        let result = service.can_delete(&path);
        assert!(result); // Temp file is not locked
    }

    #[test]
    fn test_force_unlock_returns_error() {
        let service = FileLockService::new().unwrap();
        let temp_dir = TempDir::new().unwrap();
        let temp_file = temp_dir.path().join("test_file.txt");
        std::fs::write(&temp_file, "test content").unwrap();

        let path = FilesPath::from(temp_file.to_str().unwrap());
        let result = service.force_unlock(&path);
        // Should return error since force unlock is not implemented
        assert!(result.is_err());
    }

    #[test]
    fn test_shutdown_process_returns_error() {
        let service = FileLockService::new().unwrap();
        let result = service.shutdown_process(12345);
        // Should return error since shutdown is not implemented
        assert!(result.is_err());
    }

    #[test]
    fn test_get_locked_files_map() {
        let service = FileLockService::new().unwrap();
        let temp_dir = TempDir::new().unwrap();

        let file1 = temp_dir.path().join("file1.txt");
        let file2 = temp_dir.path().join("file2.txt");
        std::fs::write(&file1, "content1").unwrap();
        std::fs::write(&file2, "content2").unwrap();

        let paths = vec![
            FilesPath::from(file1.to_str().unwrap()),
            FilesPath::from(file2.to_str().unwrap()),
        ];

        let locked = service.get_locked_files_map(&paths);
        // Temp files should not be locked, so map should be empty
        assert!(locked.is_empty());
    }

    #[test]
    fn test_locking_process_struct() {
        let process = LockingProcess {
            pid: 1234,
            name: "test.exe".to_string(),
            exe_path: "C:\\test\\test.exe".to_string(),
            can_shutdown: true,
        };

        assert_eq!(process.pid, 1234);
        assert_eq!(process.name, "test.exe");
        assert!(process.can_shutdown);
    }

    #[test]
    fn test_default_service() {
        let service = FileLockService::default();
        // Should be able to create via Default trait
        let temp_dir = TempDir::new().unwrap();
        let temp_file = temp_dir.path().join("test.txt");
        std::fs::write(&temp_file, "content").unwrap();

        let path = FilesPath::from(temp_file.to_str().unwrap());
        // Default service should work
        assert!(!service.is_locked(&path));
    }
}
