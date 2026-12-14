pub mod folder_thumbnail;
pub mod windows;

#[cfg(target_os = "windows")]
pub use windows::desktop_ini_service;
pub use windows::drive_service as drives;
pub use windows::fast_list;
pub use windows::ocr_service as ocr;
pub use windows::recycle_bin_service as recycle_bin;
#[cfg(target_os = "windows")]
pub use windows::shell;
#[cfg(target_os = "windows")]
pub use windows::shell_service;
pub use windows::usn_journal;
#[cfg(target_os = "windows")]
pub use windows::wallpaper_service;
#[cfg(target_os = "windows")]
pub use windows::windows_interop;
#[cfg(target_os = "windows")]
pub use windows::wmi_service;
