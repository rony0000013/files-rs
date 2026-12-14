pub mod folder_thumbnail;
pub mod windows;

// Convenience aliases used across core/storage/app
pub use windows::drive_service as drives;
pub use windows::ocr_service as ocr;
pub use windows::recycle_bin_service as recycle_bin;

// Full platform facade so modules outside `src/platform/` import `crate::platform::*`
// rather than reaching into `crate::platform::windows::*`.
pub use windows::{
    bitlocker_service, classic_menu, cloud_drive_service, cloud_filter_service,
    default_file_manager_service, desktop_ini_service, drive_service, fast_list,
    format_drive_service, gpu_preference_service, install_service, jump_list_service, media_player,
    mtp_device_service, network_credentials_service, ocr_service, office_preview_host,
    open_in_ide_service, quick_access_service, recent_items_service, recycle_bin_service,
    run_as_service, share_service, shell, shell_menu_service, shell_new_service,
    shell_preview_service, shell_service, start_menu_pin_service, taskbar_service,
    thumbnail_service, toast_service, usn_journal, wallpaper_service, windows_interop,
    wmi_service, wsl_service,
};
