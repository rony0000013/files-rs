//! Cloud Filter Service
//! Implements IStorageProviderStatusUISourceFactory for quota and sync status.
//! Provides Windows Cloud Files API integration for monitoring cloud storage providers.

use crate::core::path_util::FilesPath;
use anyhow::Result;
use serde::{Deserialize, Serialize};
#[cfg(windows)]
use std::collections::HashMap;
#[cfg(windows)]
use std::sync::RwLock;

/// Cloud file sync status
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CloudSyncStatus {
    Unknown,
    #[default]
    NotTracked,      // File is not in the cloud
    Synced,          // File is synced and up-to-date
    CloudOnly,       // Online-only placeholder (not hydrated locally)
    LocallyAvailable,// Synced and available locally
    AlwaysAvailable, // Pinned to always keep on this device
    Syncing,         // File is currently syncing
    PendingUpload,   // Local changes pending upload
    PendingDownload, // Remote changes pending download
    PendingDelete,   // File pending deletion
    Conflict,        // Sync conflict detected
    Error,           // Sync error occurred
    Excluded,        // File excluded from sync (e.g., selective sync)
}

/// Information about a cloud storage provider
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CloudProviderStatus {
    pub provider_name: String,
    pub mount_point: FilesPath,
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub free_bytes: u64,
    pub is_available: bool,
    pub sync_status: CloudSyncStatus,
}

/// Cloud Filter Service for monitoring cloud storage providers
/// Provides sync status and quota information via Windows Cloud Files API.
pub struct CloudFilterService {
    #[cfg(windows)]
    providers: RwLock<HashMap<String, CloudProviderStatus>>,
}

impl CloudFilterService {
    pub fn new() -> Self {
        Self {
            #[cfg(windows)]
            providers: RwLock::new(HashMap::new()),
        }
    }

    /// Get the sync status of a file or directory
    #[cfg(windows)]
    pub fn get_sync_status(path: &FilesPath) -> Result<CloudSyncStatus> {
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::Storage::FileSystem::{
            CreateFileW, GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
            FILE_FLAGS_AND_ATTRIBUTES, FILE_FLAG_BACKUP_SEMANTICS,
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_MODE, FILE_SHARE_READ, FILE_SHARE_WRITE,
            OPEN_EXISTING,
        };

        let wide_path: Vec<u16> = path
            .as_path()
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        unsafe {
            let handle = CreateFileW(
                windows::core::PCWSTR(wide_path.as_ptr()),
                0u32,
                FILE_SHARE_MODE(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0),
                std::option::Option::None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(
                    FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OPEN_REPARSE_POINT.0,
                ),
                None,
            );

            let handle = match handle {
                Ok(h) => h,
                Err(_) => return Ok(CloudSyncStatus::Unknown),
            };

            let mut file_info: BY_HANDLE_FILE_INFORMATION = std::mem::zeroed();
            let result = GetFileInformationByHandle(handle, &mut file_info);
            let _ = CloseHandle(handle);

            const FILE_ATTRIBUTE_OFFLINE: u32 = 0x0000_1000;
            const FILE_ATTRIBUTE_RECALL_ON_OPEN: u32 = 0x0004_0000;
            const FILE_ATTRIBUTE_PINNED: u32 = 0x0008_0000;
            const FILE_ATTRIBUTE_UNPINNED: u32 = 0x0010_0000;
            const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;

            if result.is_ok() {
                let attrs = file_info.dwFileAttributes;
                if (attrs
                    & (FILE_ATTRIBUTE_PINNED
                        | FILE_ATTRIBUTE_UNPINNED
                        | FILE_ATTRIBUTE_RECALL_ON_OPEN
                        | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS
                        | FILE_ATTRIBUTE_OFFLINE))
                    != 0
                {
                    if (attrs & FILE_ATTRIBUTE_PINNED) != 0 {
                        return Ok(CloudSyncStatus::Synced);
                    }
                    if (attrs
                        & (FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS | FILE_ATTRIBUTE_RECALL_ON_OPEN))
                        != 0
                    {
                        return Ok(CloudSyncStatus::Syncing);
                    }
                    return Ok(CloudSyncStatus::Synced);
                }
            }

            Ok(CloudSyncStatus::NotTracked)
        }
    }

    #[cfg(not(windows))]
    pub fn get_sync_status(_path: &FilesPath) -> Result<CloudSyncStatus> {
        Ok(CloudSyncStatus::NotTracked)
    }

    /// Fast zero-syscall sync status classification from Win32 `dwFileAttributes`
    /// (already obtained from `std::fs::metadata`).
    pub fn status_from_win32_attrs(
        attrs: u32,
        path: &std::path::Path,
        is_cloud_root: bool,
    ) -> CloudSyncStatus {
        const FILE_ATTRIBUTE_OFFLINE: u32 = 0x0000_1000;
        const FILE_ATTRIBUTE_RECALL_ON_OPEN: u32 = 0x0004_0000;
        const FILE_ATTRIBUTE_PINNED: u32 = 0x0008_0000;
        const FILE_ATTRIBUTE_UNPINNED: u32 = 0x0010_0000;
        const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;

        if (attrs & FILE_ATTRIBUTE_PINNED) != 0 {
            return CloudSyncStatus::AlwaysAvailable;
        }
        if (attrs
            & (FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS
                | FILE_ATTRIBUTE_RECALL_ON_OPEN
                | FILE_ATTRIBUTE_OFFLINE))
            != 0
        {
            return CloudSyncStatus::CloudOnly;
        }
        if (attrs & FILE_ATTRIBUTE_UNPINNED) != 0 {
            return CloudSyncStatus::LocallyAvailable;
        }
        if is_cloud_root {
            if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                let ext_l = ext.to_ascii_lowercase();
                if matches!(
                    ext_l.as_str(),
                    "gdoc" | "gsheet" | "gslides" | "gdraw" | "gform" | "gmap" | "gsite" | "gscript"
                ) {
                    return CloudSyncStatus::CloudOnly;
                }
            }
            return CloudSyncStatus::LocallyAvailable;
        }
        CloudSyncStatus::NotTracked
    }

    /// Get the sync status description (human-readable)
    pub fn get_sync_status_description(status: CloudSyncStatus) -> &'static str {
        match status {
            CloudSyncStatus::Unknown => "Unknown",
            CloudSyncStatus::NotTracked => "Not tracked",
            CloudSyncStatus::Synced => "Synced",
            CloudSyncStatus::CloudOnly => "Online-only",
            CloudSyncStatus::LocallyAvailable => "Available on this device",
            CloudSyncStatus::AlwaysAvailable => "Always available on this device",
            CloudSyncStatus::Syncing => "Syncing",
            CloudSyncStatus::PendingUpload => "Pending upload",
            CloudSyncStatus::PendingDownload => "Pending download",
            CloudSyncStatus::PendingDelete => "Pending delete",
            CloudSyncStatus::Conflict => "Conflict",
            CloudSyncStatus::Error => "Error",
            CloudSyncStatus::Excluded => "Excluded",
        }
    }

    /// Check if a path is a cloud provider mount point
    #[cfg(windows)]
    pub fn is_cloud_provider_path(path: &FilesPath) -> bool {
        use winreg::enums::*;
        use winreg::RegKey;

        let path_str = path.as_path().to_string_lossy().to_lowercase();

        // Check for known cloud provider paths
        let cloud_indicators = [
            "onedrive",
            "google drive",
            "my drive",
            "shared drives",
            "dropbox",
            "icloud",
            "box",
            "pcloud",
        ];

        for indicator in &cloud_indicators {
            if path_str.contains(indicator) {
                return true;
            }
        }

        // Check if drive root is a known mounted cloud drive (e.g. G:\ Google Drive)
        if path_str.len() >= 2 && path_str.as_bytes()[1] == b':' {
            let root_prefix = format!("{}\\", &path_str[..2]);
            for cd in crate::platform::windows::cloud_drive_service::enumerate_cloud_drives() {
                let cd_root = cd.root.to_string_lossy().to_lowercase();
                if !cd_root.is_empty()
                    && (path_str.starts_with(&cd_root) || root_prefix.eq_ignore_ascii_case(&cd_root))
                {
                    return true;
                }
            }
        }

        // Check SyncRootManager in HKLM against the candidate path
        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        let path_lower = path.to_string_lossy().to_lowercase();
        if let Ok(sync_roots) = hklm.open_subkey(
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\SyncRootManager",
        ) {
            for subkey_name in sync_roots.enum_keys().filter_map(|r| r.ok()) {
                if let Ok(ns_key) = sync_roots.open_subkey(format!("{}\\UserSyncRoots", subkey_name))
                {
                    for (_, val) in ns_key.enum_values().filter_map(|r| r.ok()) {
                        let root_str = val.to_string().to_lowercase();
                        if !root_str.is_empty() && path_lower.starts_with(&root_str) {
                            return true;
                        }
                    }
                }
            }
        }

        false
    }

    #[cfg(not(windows))]
    pub fn is_cloud_provider_path(_path: &FilesPath) -> bool {
        false
    }

    /// Get quota information for a cloud provider
    #[cfg(windows)]
    pub fn get_provider_quota(provider_path: &FilesPath) -> Result<CloudProviderStatus> {
        use std::path::Path;

        let path_str = provider_path.as_path().to_string_lossy();
        let provider_name = Self::detect_provider_name(&path_str);

        // Use Windows API to get disk space info
        #[cfg(windows)]
        {
            
            use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

            // Get the root of the cloud provider path
            let root: String = if path_str.len() >= 3 && path_str.chars().nth(1) == Some(':') {
                format!("{}:\\", path_str.chars().next().unwrap())
            } else {
                path_str.to_string()
            };

            let wide_root: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();

            unsafe {
                let mut free_bytes: u64 = 0;
                let mut total_bytes: u64 = 0;
                let mut total_free: u64 = 0;

                let result = GetDiskFreeSpaceExW(
                    windows::core::PCWSTR(wide_root.as_ptr()),
                    Some(&mut free_bytes),
                    Some(&mut total_bytes),
                    Some(&mut total_free),
                );

                if result.is_ok() {
                    return Ok(CloudProviderStatus {
                        provider_name,
                        mount_point: provider_path.clone(),
                        total_bytes,
                        used_bytes: total_bytes.saturating_sub(free_bytes),
                        free_bytes,
                        is_available: true,
                        sync_status: CloudSyncStatus::Synced,
                    });
                }
            }
        }

        Ok(CloudProviderStatus {
            provider_name,
            mount_point: provider_path.clone(),
            total_bytes: 0,
            used_bytes: 0,
            free_bytes: 0,
            is_available: Path::new(path_str.as_ref()).exists(),
            sync_status: CloudSyncStatus::Unknown,
        })
    }

    #[cfg(not(windows))]
    pub fn get_provider_quota(provider_path: &FilesPath) -> Result<CloudProviderStatus> {
        Ok(CloudProviderStatus {
            provider_name: "Unknown".to_string(),
            mount_point: provider_path.clone(),
            total_bytes: 0,
            used_bytes: 0,
            free_bytes: 0,
            is_available: false,
            sync_status: CloudSyncStatus::Unknown,
        })
    }

    /// Detect cloud provider name from path
    #[cfg_attr(not(windows), allow(dead_code))]
    fn detect_provider_name(path: &str) -> String {
        let path_lower = path.to_lowercase();
        if path_lower.contains("onedrive") {
            "OneDrive".to_string()
        } else if path_lower.contains("google drive") || path_lower.contains("gdriv") {
            "Google Drive".to_string()
        } else if path_lower.contains("dropbox") {
            "Dropbox".to_string()
        } else if path_lower.contains("icloud") {
            "iCloud Drive".to_string()
        } else if path_lower.contains("box") {
            "Box".to_string()
        } else if path_lower.contains("pcloud") {
            "pCloud".to_string()
        } else {
            "Cloud Storage".to_string()
        }
    }

    /// Update provider status cache
    #[cfg(windows)]
    pub fn update_provider_cache(&self) -> Result<()> {
        use std::env;

        let mut providers = self.providers.write().unwrap();
        providers.clear();

        // Common cloud provider locations
        let user_profile = env::var("USERPROFILE").unwrap_or_default();

        let known_providers = [
            ("OneDrive", format!("{}\\OneDrive", user_profile)),
            ("Google Drive", format!("{}\\Google Drive", user_profile)),
            ("Dropbox", format!("{}\\Dropbox", user_profile)),
        ];

        for (name, path_str) in known_providers {
            if std::path::Path::new(&path_str).exists() {
                let path = FilesPath::from(path_str.as_str());
                if let Ok(status) = Self::get_provider_quota(&path) {
                    providers.insert(name.to_string(), status);
                }
            }
        }

        Ok(())
    }

    #[cfg(not(windows))]
    pub fn update_provider_cache(&self) -> Result<()> {
        Ok(())
    }

    /// Get cached provider statuses
    pub fn get_cached_providers(&self) -> Vec<CloudProviderStatus> {
        #[cfg(windows)]
        {
            let providers = self.providers.read().unwrap();
            providers.values().cloned().collect()
        }
        #[cfg(not(windows))]
        Vec::new()
    }

    /// Compute updated Win32 attributes for pinning (`Always keep on this device`).
    pub fn attrs_with_pinned(attrs: u32) -> u32 {
        const FILE_ATTRIBUTE_PINNED: u32 = 0x0008_0000;
        const FILE_ATTRIBUTE_UNPINNED: u32 = 0x0010_0000;
        (attrs | FILE_ATTRIBUTE_PINNED) & !FILE_ATTRIBUTE_UNPINNED
    }

    /// Compute updated Win32 attributes for unpinning (`Free up space`).
    pub fn attrs_with_unpinned(attrs: u32) -> u32 {
        const FILE_ATTRIBUTE_PINNED: u32 = 0x0008_0000;
        const FILE_ATTRIBUTE_UNPINNED: u32 = 0x0010_0000;
        (attrs | FILE_ATTRIBUTE_UNPINNED) & !FILE_ATTRIBUTE_PINNED
    }

    /// Mark a cloud-synced file or folder as "Always keep on this device".
    pub fn pin_always_keep_local(path: &FilesPath) -> Result<()> {
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            use windows::core::PCWSTR;
            use windows::Win32::Storage::FileSystem::{
                GetFileAttributesW, SetFileAttributesW, FILE_FLAGS_AND_ATTRIBUTES,
                INVALID_FILE_ATTRIBUTES,
            };
            let wide: Vec<u16> = path
                .as_path()
                .as_os_str()
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            let attrs = unsafe { GetFileAttributesW(PCWSTR(wide.as_ptr())) };
            if attrs == INVALID_FILE_ATTRIBUTES {
                anyhow::bail!("Failed to read attributes for {}", path.as_path().display());
            }
            let updated = Self::attrs_with_pinned(attrs);
            unsafe {
                SetFileAttributesW(PCWSTR(wide.as_ptr()), FILE_FLAGS_AND_ATTRIBUTES(updated))
            }?;
            Ok(())
        }
        #[cfg(not(windows))]
        {
            let _ = path;
            anyhow::bail!("Cloud hydration pinning is only supported on Windows")
        }
    }

    /// Mark a cloud-synced file or folder as "Free up space" (online-only placeholder).
    pub fn unpin_free_up_space(path: &FilesPath) -> Result<()> {
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            use windows::core::PCWSTR;
            use windows::Win32::Storage::FileSystem::{
                GetFileAttributesW, SetFileAttributesW, FILE_FLAGS_AND_ATTRIBUTES,
                INVALID_FILE_ATTRIBUTES,
            };
            let wide: Vec<u16> = path
                .as_path()
                .as_os_str()
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            let attrs = unsafe { GetFileAttributesW(PCWSTR(wide.as_ptr())) };
            if attrs == INVALID_FILE_ATTRIBUTES {
                anyhow::bail!("Failed to read attributes for {}", path.as_path().display());
            }
            let updated = Self::attrs_with_unpinned(attrs);
            unsafe {
                SetFileAttributesW(PCWSTR(wide.as_ptr()), FILE_FLAGS_AND_ATTRIBUTES(updated))
            }?;
            Ok(())
        }
        #[cfg(not(windows))]
        {
            let _ = path;
            anyhow::bail!("Cloud hydration unpinning is only supported on Windows")
        }
    }
}

impl Default for CloudFilterService {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn test_cloud_filter_service_creation() {
        let service = CloudFilterService::new();
        assert!(service.get_cached_providers().is_empty());
    }

    #[test]
    fn test_sync_status_description() {
        assert_eq!(
            CloudFilterService::get_sync_status_description(CloudSyncStatus::Synced),
            "Synced"
        );
        assert_eq!(
            CloudFilterService::get_sync_status_description(CloudSyncStatus::Syncing),
            "Syncing"
        );
        assert_eq!(
            CloudFilterService::get_sync_status_description(CloudSyncStatus::Conflict),
            "Conflict"
        );
    }

    #[test]
    fn test_detect_provider_name() {
        assert_eq!(
            CloudFilterService::detect_provider_name("C:\\Users\\Test\\OneDrive\\Docs"),
            "OneDrive"
        );
        assert_eq!(
            CloudFilterService::detect_provider_name("D:\\Dropbox\\Files"),
            "Dropbox"
        );
        assert_eq!(
            CloudFilterService::detect_provider_name("E:\\Google Drive"),
            "Google Drive"
        );
        assert_eq!(
            CloudFilterService::detect_provider_name("C:\\Random\\Folder"),
            "Cloud Storage"
        );
    }

    #[test]
    fn test_is_cloud_provider_path() {
        let onedrive_path = FilesPath::from("C:\\Users\\Test\\OneDrive\\Documents");
        assert!(CloudFilterService::is_cloud_provider_path(&onedrive_path));

        let normal_path = FilesPath::from("C:\\Windows\\System32");
        assert!(!CloudFilterService::is_cloud_provider_path(&normal_path));
    }

    #[tokio::test]
    async fn test_get_sync_status() {
        let path = FilesPath::from("C:\\Users");
        let status = CloudFilterService::get_sync_status(&path);
        assert!(status.is_ok());
    }

    #[test]
    fn test_status_from_win32_attrs() {
        use std::path::Path;
        const PINNED: u32 = 0x0008_0000;
        const UNPINNED: u32 = 0x0010_0000;
        const RECALL: u32 = 0x0040_0000;

        assert_eq!(
            CloudFilterService::status_from_win32_attrs(PINNED, Path::new("G:\\a.pdf"), true),
            CloudSyncStatus::AlwaysAvailable
        );
        assert_eq!(
            CloudFilterService::status_from_win32_attrs(RECALL, Path::new("G:\\b.pdf"), true),
            CloudSyncStatus::CloudOnly
        );
        assert_eq!(
            CloudFilterService::status_from_win32_attrs(UNPINNED, Path::new("G:\\c.pdf"), true),
            CloudSyncStatus::LocallyAvailable
        );
        assert_eq!(
            CloudFilterService::status_from_win32_attrs(0, Path::new("G:\\doc.gdoc"), true),
            CloudSyncStatus::CloudOnly
        );
        assert_eq!(
            CloudFilterService::status_from_win32_attrs(0, Path::new("G:\\local.zip"), true),
            CloudSyncStatus::LocallyAvailable
        );
        assert_eq!(
            CloudFilterService::status_from_win32_attrs(0, Path::new("C:\\local.zip"), false),
            CloudSyncStatus::NotTracked
        );
    }
}
