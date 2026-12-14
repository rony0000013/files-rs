pub use files_core::date_formatter;
pub mod extended_metadata;
pub use files_core::git_service;
pub use files_core::icon_cache;
pub mod metadata;
pub use files_core::name_index;
pub mod search;
pub use files_core::domain_tag_service as tag_service;
pub use files_core::thumbnail_cache;

// Explicit re-exports
pub use metadata::FileItem;
