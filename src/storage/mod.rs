pub mod ads;
pub mod archive_service;
pub mod desktop_ini;
pub mod folder_size;
pub mod preview_adapters;
pub mod preview_service;
pub mod rclone_service;
pub mod remote_vfs;
pub mod security_service;
#[allow(clippy::module_inception)]
pub mod storage;

// Explicit re-exports for types used via `crate::storage::TypeName`
pub use storage::{
    DefaultFileOperationService, FileEvent, FileMetadata, FileOperationService, FileType,
    FileWatcher, LocalFileSystem, StorableItem, StorageService,
};
