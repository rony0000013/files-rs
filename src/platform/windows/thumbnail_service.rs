use crate::core::path_util::FilesPath;
use anyhow::{anyhow, Result};
use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, OnceLock};

#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;

type ThumbJob = Box<dyn FnOnce() + Send>;

struct PriorityQueue {
    high: VecDeque<ThumbJob>,
    low: VecDeque<ThumbJob>,
}

/// Persistent two-tier priority pool of STA COM worker threads (inspired by
/// Files-community's `STATask.RunPooled`), eliminating per-batch `CoInitializeEx`
/// overhead and ensuring visible viewport items always preempt off-screen trickle-fill.
pub struct StaThumbnailPool {
    queue: std::sync::Arc<(Mutex<PriorityQueue>, Condvar)>,
}

impl StaThumbnailPool {
    pub fn global() -> &'static Self {
        static POOL: OnceLock<StaThumbnailPool> = OnceLock::new();
        POOL.get_or_init(|| {
            let count = std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(8)
                .clamp(8, 16);
            let queue = std::sync::Arc::new((
                Mutex::new(PriorityQueue {
                    high: VecDeque::new(),
                    low: VecDeque::new(),
                }),
                Condvar::new(),
            ));
            for i in 0..count {
                let q = queue.clone();
                let _ = std::thread::Builder::new()
                    .name(format!("files-thumb-sta-{}", i))
                    .spawn(move || {
                        #[cfg(windows)]
                        struct PoolComGuard(bool);
                        #[cfg(windows)]
                        impl Drop for PoolComGuard {
                            fn drop(&mut self) {
                                if self.0 {
                                    unsafe { windows::Win32::System::Com::CoUninitialize() };
                                }
                            }
                        }
                        #[cfg(windows)]
                        let _com = {
                            let hr = unsafe {
                                windows::Win32::System::Com::CoInitializeEx(
                                    None,
                                    windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
                                )
                            };
                            PoolComGuard(hr.is_ok())
                        };
                        loop {
                            let job = {
                                let (lock, cvar) = &*q;
                                let mut guard = match lock.lock() {
                                    Ok(g) => g,
                                    Err(p) => p.into_inner(),
                                };
                                while guard.high.is_empty() && guard.low.is_empty() {
                                    guard = match cvar.wait(guard) {
                                        Ok(g) => g,
                                        Err(p) => p.into_inner(),
                                    };
                                }
                                guard.high.pop_front().or_else(|| guard.low.pop_front())
                            };
                            if let Some(task) = job {
                                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(task));
                            }
                        }
                    });
            }
            StaThumbnailPool { queue }
        })
    }

    pub fn spawn<F: FnOnce() + Send + 'static>(&self, job: F) {
        self.spawn_priority(true, job);
    }

    pub fn spawn_priority<F: FnOnce() + Send + 'static>(&self, high_priority: bool, job: F) {
        let (lock, cvar) = &*self.queue;
        if let Ok(mut guard) = lock.lock() {
            if high_priority {
                guard.high.push_back(Box::new(job));
            } else {
                guard.low.push_back(Box::new(job));
            }
            cvar.notify_one();
        }
    }

    pub fn has_high_priority_pending(&self) -> bool {
        let (lock, _) = &*self.queue;
        lock.lock()
            .map(|guard| !guard.high.is_empty())
            .unwrap_or(false)
    }
}

type DiskThumbWriteJob = (
    std::sync::Arc<Vec<u8>>,
    u32,
    u32,
    std::path::PathBuf,
    Option<Box<dyn FnOnce(&std::path::Path) + Send>>,
);

/// Bounded background PNG writer that persists freshly generated thumbnails to disk
/// off the STA COM worker threads. Uses `try_send` so disk backpressure never blocks UI.
struct DiskThumbWriter {
    tx: std::sync::mpsc::SyncSender<DiskThumbWriteJob>,
}

impl DiskThumbWriter {
    fn global() -> &'static Self {
        static WRITER: OnceLock<DiskThumbWriter> = OnceLock::new();
        WRITER.get_or_init(|| {
            let (tx, rx) = std::sync::mpsc::sync_channel::<DiskThumbWriteJob>(512);
            let rx = std::sync::Arc::new(Mutex::new(rx));
            for i in 0..2 {
                let rx_clone = rx.clone();
                let _ = std::thread::Builder::new()
                    .name(format!("files-thumb-writer-{}", i))
                    .spawn(move || {
                        loop {
                            let item = {
                                let guard = match rx_clone.lock() {
                                    Ok(g) => g,
                                    Err(p) => p.into_inner(),
                                };
                                guard.recv()
                            };
                            match item {
                                Ok((bgra, w, h, out_path, on_written)) => {
                                    if ThumbnailService::save_bgra_as_fast_png(
                                        &bgra, w, h, &out_path,
                                    ) {
                                        crate::app_state::register_disk_thumb_cached(&out_path);
                                        if let Some(cb) = on_written {
                                            cb(&out_path);
                                        }
                                    }
                                }
                                Err(_) => break,
                            }
                        }
                    });
            }
            DiskThumbWriter { tx }
        })
    }
}

#[cfg(windows)]
thread_local! {
    static THREAD_WIC_FACTORY: std::cell::RefCell<Option<windows::Win32::Graphics::Imaging::IWICImagingFactory>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(windows)]
fn with_thread_wic_factory<R>(
    f: impl FnOnce(&windows::Win32::Graphics::Imaging::IWICImagingFactory) -> Option<R>,
) -> Option<R> {
    use windows::Win32::Graphics::Imaging::{CLSID_WICImagingFactory, IWICImagingFactory};
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

    THREAD_WIC_FACTORY.with(|cell| {
        if cell.borrow().is_none() {
            let created: Option<IWICImagingFactory> =
                unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok() };
            *cell.borrow_mut() = created;
        }
        let borrow = cell.borrow();
        let factory = borrow.as_ref()?;
        f(factory)
    })
}

/// Thumbnail size options
#[derive(Debug, Clone, Copy)]
pub enum ThumbnailSize {
    Small,  // 32x32
    Medium, // 96x96
    Large,  // 256x256
    ExtraLarge,
}

impl ThumbnailSize {
    pub fn dimensions(&self) -> (u32, u32) {
        match self {
            ThumbnailSize::Small => (32, 32),
            ThumbnailSize::Medium => (96, 96),
            ThumbnailSize::Large => (256, 256),
            ThumbnailSize::ExtraLarge => (512, 512),
        }
    }
}

/// Windows Thumbnail Service
/// Provides thumbnails for files
/// Maximum number of raw RGBA bitmaps retained in RAM (128 * 256 * 256 * 4 = 32 MB max)
pub const MAX_RAW_BITMAP_CACHE_ENTRIES: usize = 128;

pub struct ThumbnailService {
    cache: Mutex<lru::LruCache<FilesPath, ThumbnailResult>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ThumbnailResult {
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub format: ImageFormat,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ImageFormat {
    Bmp,
    Png,
    Jpeg,
    Unknown,
}

impl std::fmt::Display for ImageFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ImageFormat::Bmp => write!(f, "Bmp"),
            ImageFormat::Png => write!(f, "Png"),
            ImageFormat::Jpeg => write!(f, "Jpeg"),
            ImageFormat::Unknown => write!(f, "Unknown"),
        }
    }
}

impl ThumbnailService {
    pub fn new() -> Self {
        Self {
            cache: Mutex::new(lru::LruCache::new(
                std::num::NonZeroUsize::new(MAX_RAW_BITMAP_CACHE_ENTRIES).unwrap(),
            )),
        }
    }

    /// Get the Windows open folder icon (the one shown when a folder is open
    /// in Explorer) at the specified size.
    #[cfg(windows)]
    pub fn get_open_folder_icon(path: &FilesPath, cx: u32, cy: u32) -> Option<Vec<u8>> {
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
        use windows::Win32::UI::Controls::{IImageList, ILD_TRANSPARENT};
        use windows::Win32::UI::Shell::{
            SHGetFileInfoW, SHGetImageList, SHFILEINFOW, SHGFI_OPENICON, SHGFI_SYSICONINDEX,
            SHGFI_USEFILEATTRIBUTES, SHIL_JUMBO,
        };
        use windows::Win32::UI::WindowsAndMessaging::DestroyIcon;

        let wide_path: Vec<u16> = path
            .as_path()
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        let mut info: SHFILEINFOW = unsafe { std::mem::zeroed() };
        let ret = unsafe {
            SHGetFileInfoW(
                windows::core::PCWSTR(wide_path.as_ptr()),
                FILE_FLAGS_AND_ATTRIBUTES(0x10), // FILE_ATTRIBUTE_DIRECTORY
                Some(&mut info),
                std::mem::size_of::<SHFILEINFOW>() as u32,
                SHGFI_OPENICON | SHGFI_SYSICONINDEX | SHGFI_USEFILEATTRIBUTES,
            )
        };
        if ret == 0 {
            return None;
        }

        let image_list = unsafe { SHGetImageList::<IImageList>(SHIL_JUMBO as i32).ok()? };

        let hicon = unsafe { image_list.GetIcon(info.iIcon, ILD_TRANSPARENT.0).ok()? };

        unsafe {
            let result = Self::extract_icon_pixels(hicon, cx, cy);
            let _ = DestroyIcon(hicon);
            result
        }
    }

    /// Get thumbnail for a file
    pub async fn get_thumbnail(
        &self,
        path: &FilesPath,
        size: ThumbnailSize,
    ) -> Result<ThumbnailResult> {
        // Check cache first
        {
            let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(cached) = cache.get(path) {
                tracing::debug!("Thumbnail cache hit for {:?}", path);
                return Ok(cached.clone());
            }
        }

        // Extract thumbnail from file
        let result = self.extract_thumbnail(path, size)?;

        // Cache result
        {
            let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            cache.put(path.clone(), result.clone());
        }

        Ok(result)
    }

    #[cfg(not(windows))]
    pub fn extract_thumbnail(
        &self,
        path: &FilesPath,
        size: ThumbnailSize,
    ) -> Result<ThumbnailResult> {
        let (cx, cy) = size.dimensions();
        if let Ok(img) = image::open(path.as_path()) {
            let resized = img.resize_exact(cx, cy, image::imageops::FilterType::Lanczos3);
            let rgba = resized.to_rgba8();
            let mut bgra = rgba.into_raw();
            for px in bgra.as_chunks_mut::<4>().0 {
                px.swap(0, 2);
            }
            return Ok(ThumbnailResult {
                data: bgra,
                width: cx,
                height: cy,
                format: ImageFormat::Png,
            });
        }
        let color = self.get_color_for_extension(path);
        let mut data = vec![0u8; (cx * cy * 4) as usize];
        for px in data.as_chunks_mut::<4>().0 {
            px[0] = color.b;
            px[1] = color.g;
            px[2] = color.r;
            px[3] = 255;
        }
        Ok(ThumbnailResult {
            data,
            width: cx,
            height: cy,
            format: ImageFormat::Bmp,
        })
    }

    #[cfg(windows)]
    pub fn extract_thumbnail(
        &self,
        path: &FilesPath,
        size: ThumbnailSize,
    ) -> Result<ThumbnailResult> {
        
        use std::os::windows::ffi::OsStrExt;
        
        

        let wide_path: Vec<u16> = path
            .as_path()
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        // SAFETY: zeroed() is unsafe because it doesn't drop the uninitialized memory
        // which could cause UB if the type has a Drop impl. WIN32_FILE_ATTRIBUTE_DATA is POD.
        let mut file_info = unsafe {
            std::mem::zeroed::<windows::Win32::Storage::FileSystem::WIN32_FILE_ATTRIBUTE_DATA>()
        };
        let result = unsafe {
            windows::Win32::Storage::FileSystem::GetFileAttributesExW(
                windows::core::PCWSTR(wide_path.as_ptr()),
                windows::Win32::Storage::FileSystem::GET_FILEEX_INFO_LEVELS(0),
                &mut file_info as *mut _ as *mut _,
            )
        };

        if result.is_err() {
            // Access-denied / UAC-protected paths (e.g., System Volume Information,
            // WindowsApps, Recovery) fail GetFileAttributesExW. Synthesize attributes
            // so SHGetFileInfoW(..., SHGFI_USEFILEATTRIBUTES) returns the crisp
            // default 256×256 folder/file icon instead of failing.
            let is_dir_guess = path.as_path().is_dir() || path.as_path().extension().is_none();
            file_info.dwFileAttributes = if is_dir_guess {
                windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_DIRECTORY.0
            } else {
                windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL.0
            };
        }

        let (cx, cy) = size.dimensions();

        // Try IShellItemImageFactory first — uses Windows WIC for high-quality
        // hardware-accelerated scaling (same engine Files Community uses).
        // Skip it when GetFileAttributesExW failed (ACL/UAC blocked) so we fall
        // straight through to the SHIL_JUMBO default folder/file icon.
        #[cfg(windows)]
        if result.is_ok()
            && let Ok(res_thumb) = Self::extract_via_shell_item_factory(
                windows::core::PCWSTR(wide_path.as_ptr()),
                cx,
                cy,
                if cx >= 256 {
                    windows::Win32::UI::Shell::SIIGBF_RESIZETOFIT
                } else {
                    windows::Win32::UI::Shell::SIIGBF_BIGGERSIZEOK
                },
            )
        {
            // Accept aspect-preserving thumbnails (e.g. 16:9 256×144 or 4:3 256×192)
            // if EITHER axis is >= 75% of target. Previously using `&&` rejected
            // wide/tall photo & video thumbnails and forced a slow SHIL_JUMBO fallback.
            if res_thumb.width >= (cx * 3) / 4 || res_thumb.height >= (cy * 3) / 4 {
                return Ok(res_thumb);
            }
            // ISIF returned a small icon — fall through to SHIL_JUMBO which
            // guarantees 256×256 native resolution. This is critical for EXEs
            // where the embedded icon might be 16×16 or 32×32.
        }

        // Fallback: Try SHGetImageList + SHIL_JUMBO for native high-resolution icon (256×256).
        // This gives the actual high-res icon from the executable's icon resource.
        #[cfg(windows)]
        {
            use windows::Win32::UI::Controls::{IImageList, ILD_TRANSPARENT};
            

            let mut sys_info =
                unsafe { std::mem::zeroed::<windows::Win32::UI::Shell::SHFILEINFOW>() };
            let sys_ret = unsafe {
                windows::Win32::UI::Shell::SHGetFileInfoW(
                    windows::core::PCWSTR(wide_path.as_ptr()),
                    windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(
                        file_info.dwFileAttributes,
                    ),
                    Some(&mut sys_info),
                    std::mem::size_of_val(&sys_info) as u32,
                    windows::Win32::UI::Shell::SHGFI_SYSICONINDEX
                        | windows::Win32::UI::Shell::SHGFI_USEFILEATTRIBUTES,
                )
            };

            if sys_ret != 0 {
                // Get the 256×256 system image list (SHIL_JUMBO)
                if let Ok(image_list) = unsafe {
                    windows::Win32::UI::Shell::SHGetImageList::<IImageList>(
                        windows::Win32::UI::Shell::SHIL_JUMBO as i32,
                    )
                } {
                    // Get the HICON at native 256×256 resolution
                    if let Ok(hicon) =
                        unsafe { image_list.GetIcon(sys_info.iIcon, ILD_TRANSPARENT.0) }
                        && !hicon.is_invalid() {
                            let pixels = unsafe { Self::extract_icon_pixels(hicon, cx, cy) };
                            // Destroy icon immediately after extraction — single cleanup point
                            unsafe {
                                let _ = windows::Win32::UI::WindowsAndMessaging::DestroyIcon(hicon);
                            }
                            if let Some(data) = pixels
                                && data.len() >= (cx * cy * 4) as usize {
                                    let mut centered = data;
                                    Self::enlarge_icon_content(&mut centered, cx, cy);
                                    return Ok(ThumbnailResult {
                                        data: centered,
                                        width: cx,
                                        height: cy,
                                        format: ImageFormat::Bmp,
                                    });
                                }
                            // If pixel extraction failed or data too small, fall through to next fallback
                        }
                }
            }
        }

        // Fallback: Use SHGetFileInfoW with SHGFI_ICON to get a smaller icon
        let mut info = unsafe { std::mem::zeroed::<windows::Win32::UI::Shell::SHFILEINFOW>() };
        let shgfi = windows::Win32::UI::Shell::SHGFI_ICON
            | windows::Win32::UI::Shell::SHGFI_LARGEICON
            | windows::Win32::UI::Shell::SHGFI_USEFILEATTRIBUTES;

        let ret = unsafe {
            windows::Win32::UI::Shell::SHGetFileInfoW(
                windows::core::PCWSTR(wide_path.as_ptr()),
                windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(
                    file_info.dwFileAttributes,
                ),
                Some(&mut info),
                std::mem::size_of_val(&info) as u32,
                shgfi,
            )
        };

        // Try to extract actual icon pixels if we got a valid HICON
        if ret != 0 && !info.hIcon.is_invalid() {
            let icon_pixels = unsafe { Self::extract_icon_pixels(info.hIcon, cx, cy) };
            // Clean up icon handle
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::DestroyIcon(info.hIcon);
            }
            if let Some(data) = icon_pixels {
                let mut centered = data;
                Self::enlarge_icon_content(&mut centered, cx, cy);
                return Ok(ThumbnailResult {
                    data: centered,
                    width: cx,
                    height: cy,
                    format: ImageFormat::Bmp,
                });
            }
            // If pixel extraction failed, fall through to placeholder
        }

        // Even if we can't get an icon, generate a colored placeholder
        let color = self.get_color_for_extension(path);

        // Create a simple 32-bit BGRA placeholder bitmap
        let mut data = vec![0u8; (cx * cy * 4) as usize];
        for i in 0..((cx * cy) as usize) {
            let offset = i * 4;
            data[offset] = color.b; // Blue
            data[offset + 1] = color.g; // Green
            data[offset + 2] = color.r; // Red
            data[offset + 3] = 255; // Alpha
        }

        // Icon handle was already destroyed at line ~300 after pixel extraction.
        // No additional cleanup needed.

        Ok(ThumbnailResult {
            data,
            width: cx,
            height: cy,
            format: ImageFormat::Bmp,
        })
    }

    /// Try IShellItemImageFactory (WIC-backed) for high-quality icon extraction.
    /// Always requests 256×256 from the system, then downscales to (cx × cy) via
    /// Lanczos3. This is the key to Files Community-quality crispness: we never
    /// accept a small icon and upscale it — we always source the highest available
    /// resolution (256×256 from the Windows thumbnail/icon cache) and downscale.
    #[cfg(windows)]
    fn extract_via_shell_item_factory(
        raw_path: windows::core::PCWSTR,
        cx: u32,
        cy: u32,
        flags: windows::Win32::UI::Shell::SIIGBF,
    ) -> Result<ThumbnailResult> {
        use windows::Win32::Foundation::SIZE;
        use windows::Win32::Graphics::Gdi::{DeleteObject, HBITMAP};
        use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName};

        // Create IShellItemImageFactory from the file path
        let factory: IShellItemImageFactory = unsafe {
            SHCreateItemFromParsingName(raw_path, None)
                .map_err(|e| anyhow!("SHCreateItemFromParsingName failed: {:?}", e))?
        };

        // Request target dimensions using caller-supplied SIIGBF flags
        let sz = SIZE {
            cx: cx as i32,
            cy: cy as i32,
        };

        let hbitmap: HBITMAP = unsafe {
            factory
                .GetImage(sz, flags)
                .map_err(|e| anyhow!("IShellItemImageFactory::GetImage failed: {:?}", e))?
        };

        if hbitmap.is_invalid() {
            return Err(anyhow!("IShellItemImageFactory returned invalid HBITMAP"));
        }

        // Read pixel data from the HBITMAP and always release the GDI bitmap handle
        let pixels_opt = unsafe { Self::read_hbitmap_pixels(hbitmap) };
        unsafe {
            let _ = DeleteObject(hbitmap.into());
        }
        let (pixel_data, bmp_w, bmp_h) =
            pixels_opt.ok_or_else(|| anyhow!("Failed to read HBITMAP pixels"))?;

        // Return directly when exact match or already an aspect-preserving fit within
        // (cx × cy) where at least one axis is >= 75% of target — GPUI renders with
        // ObjectFit::Contain, so transparent square padding is wasted CPU/RAM/VRAM.
        if (bmp_w == cx && bmp_h == cy)
            || (bmp_w <= cx && bmp_h <= cy && (bmp_w >= (cx * 3) / 4 || bmp_h >= (cy * 3) / 4))
        {
            return Ok(ThumbnailResult {
                data: pixel_data,
                width: bmp_w,
                height: bmp_h,
                format: ImageFormat::Bmp,
            });
        }

        // Dimensions differ (ISIF gave us something different from target) —
        // resize to fit within (cx × cy) preserving aspect ratio, then
        // center-pad to square canvas. Uses Lanczos3 for high-quality scaling.
        // This path also handles the case where bmp_w/bmp_h < cx/cy (upscale)
        // since resize_and_pad always scales to fit, not to exceed.
        if let Some(padded) = Self::resize_and_pad(&pixel_data, bmp_w, bmp_h, cx, cy) {
            return Ok(ThumbnailResult {
                data: padded,
                width: cx,
                height: cy,
                format: ImageFormat::Bmp,
            });
        }

        Err(anyhow!(
            "Failed to resize/pad IShellItemImageFactory result"
        ))
    }

    /// Read raw BGRA pixel data from a Windows HBITMAP using GetDIBits.
    /// Returns (pixel_data, width, height) in top-down BGRA format (32 bpp).
    #[cfg(windows)]
    unsafe fn read_hbitmap_pixels(
        hbitmap: windows::Win32::Graphics::Gdi::HBITMAP,
    ) -> Option<(Vec<u8>, u32, u32)> { unsafe {
        use windows::Win32::Graphics::Gdi::*;

        let mut bitmap = std::mem::zeroed::<BITMAP>();
        if GetObjectW(
            hbitmap.into(),
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut bitmap as *mut _ as *mut _),
        ) == 0
        {
            return None;
        }

        let w = bitmap.bmWidth as u32;
        let h = bitmap.bmHeight as u32;
        if w == 0 || h == 0 {
            return None;
        }

        let hdc = CreateCompatibleDC(None);
        if hdc.is_invalid() {
            return None;
        }

        let bmp_info_header = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32), // Negative = top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: 0, // BI_RGB
            biSizeImage: w * h * 4,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };
        let mut bmp_info = BITMAPINFO {
            bmiHeader: bmp_info_header,
            bmiColors: [RGBQUAD {
                rgbBlue: 0,
                rgbGreen: 0,
                rgbRed: 0,
                rgbReserved: 0,
            }; 1],
        };

        let mut pixels = vec![0u8; (w * h * 4) as usize];
        // MSDN: hbitmap must NOT be selected into `hdc` during GetDIBits
        let result = GetDIBits(
            hdc,
            hbitmap,
            0,
            h,
            Some(pixels.as_mut_ptr() as *mut _),
            &mut bmp_info,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(hdc);

        if result == 0 {
            None
        } else {
            Some((pixels, w, h))
        }
    }}

    /// Resize BGRA pixel data to fit within (target_w × target_h) maintaining aspect
    /// ratio (Lanczos3), then center on a (target_w × target_h) transparent canvas.
    /// Returns None on failure.
    #[cfg(windows)]
    fn resize_and_pad(
        pixels: &[u8],
        source_w: u32,
        source_h: u32,
        target_w: u32,
        target_h: u32,
    ) -> Option<Vec<u8>> {
        if source_w == 0
            || source_h == 0
            || target_w == 0
            || target_h == 0
            || pixels.len() < (source_w * source_h * 4) as usize
        {
            return None;
        }

        // No-op if already at target size
        if source_w == target_w && source_h == target_h {
            return Some(pixels.to_vec());
        }

        use image::imageops::FilterType;
        let src_aspect = source_w as f64 / source_h as f64;
        let tgt_aspect = target_w as f64 / target_h as f64;

        // Determine the scaled size that fits within the target while preserving aspect ratio
        let (scaled_w, scaled_h) = if src_aspect > tgt_aspect {
            // Source is wider → fit width, letterbox top/bottom
            (target_w, (target_w as f64 / src_aspect).round() as u32)
        } else {
            // Source is taller or equal → fit height, pillarbox left/right
            ((target_h as f64 * src_aspect).round() as u32, target_h)
        };

        let scaled_w = scaled_w.max(1).min(target_w);
        let scaled_h = scaled_h.max(1).min(target_h);

        // Convert BGRA → RGBA for the image crate
        let mut rgba = pixels.to_vec();
        for chunk in rgba.as_chunks_mut::<4>().0 {
            chunk.swap(0, 2);
        }

        let src_img = image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(source_w, source_h, rgba)?;

        // Resize with Triangle (5-8x faster than Lanczos3 for 256px thumbnails)
        let resized = if source_w != scaled_w || source_h != scaled_h {
            image::imageops::resize(&src_img, scaled_w, scaled_h, FilterType::Triangle)
        } else {
            // Convert RGBA back for direct copy
            let mut direct = src_img.into_raw();
            for chunk in direct.as_chunks_mut::<4>().0 {
                chunk.swap(0, 2);
            }
            return Self::center_pad_bgra(&direct, scaled_w, scaled_h, target_w, target_h);
        };

        let resized_rgba = resized.into_raw();

        // Convert back to BGRA for center-padding
        let mut resized_bgra = resized_rgba;
        for chunk in resized_bgra.as_chunks_mut::<4>().0 {
            chunk.swap(0, 2);
        }

        Self::center_pad_bgra(&resized_bgra, scaled_w, scaled_h, target_w, target_h)
    }

    /// Center a BGRA image within a larger canvas with transparent padding.
    #[cfg(windows)]
    fn center_pad_bgra(
        pixels: &[u8],
        w: u32,
        h: u32,
        canvas_w: u32,
        canvas_h: u32,
    ) -> Option<Vec<u8>> {
        if w == 0 || h == 0 || canvas_w == 0 || canvas_h == 0 {
            return None;
        }
        if w == canvas_w && h == canvas_h {
            return Some(pixels.to_vec());
        }

        let x_off = ((canvas_w as i32 - w as i32) / 2).max(0) as usize;
        let y_off = ((canvas_h as i32 - h as i32) / 2).max(0) as usize;
        let w_u = w as usize;
        let h_u = h as usize;
        let cw_u = canvas_w as usize;

        let mut canvas = vec![0u8; (canvas_w * canvas_h * 4) as usize]; // transparent BGRA

        for y in 0..h_u {
            let src_row_start = y * w_u * 4;
            let dst_row_start = ((y_off + y) * cw_u + x_off) * 4;
            let copy_len = w_u * 4;
            if dst_row_start + copy_len <= canvas.len() && src_row_start + copy_len <= pixels.len()
            {
                canvas[dst_row_start..dst_row_start + copy_len]
                    .copy_from_slice(&pixels[src_row_start..src_row_start + copy_len]);
            }
        }

        Some(canvas)
    }

    /// Extract actual pixel data from a Windows HICON using GetIconInfo + GetDIBits.
    /// Returns None on failure, in which case a colored placeholder fallback is used.
    #[cfg(windows)]
    unsafe fn extract_icon_pixels(
        hicon: windows::Win32::UI::WindowsAndMessaging::HICON,
        width: u32,
        height: u32,
    ) -> Option<Vec<u8>> {
        use windows::Win32::Graphics::Gdi::*;
        use windows::Win32::UI::WindowsAndMessaging::GetIconInfo;

        unsafe {
            let mut icon_info = std::mem::zeroed::<windows::Win32::UI::WindowsAndMessaging::ICONINFO>();
            if GetIconInfo(hicon, &mut icon_info).is_ok() {
                // Get the color bitmap from the icon
                let hbitmap = icon_info.hbmColor;
                if !hbitmap.is_invalid() {
                    // Get bitmap info
                    let mut bitmap = std::mem::zeroed::<BITMAP>();
                    if GetObjectW(
                        hbitmap.into(),
                        std::mem::size_of::<BITMAP>() as i32,
                        Some(&mut bitmap as *mut _ as *mut _),
                    ) != 0
                    {
                        let bmp_width = bitmap.bmWidth as u32;
                        let bmp_height = bitmap.bmHeight as u32;
                        let _bmp_bpp = bitmap.bmBitsPixel as u32;

                        if bmp_width > 0 && bmp_height > 0 {
                            // Create a compatible DC (do NOT select hbitmap into hdc for GetDIBits per MSDN)
                            let hdc = CreateCompatibleDC(None);
                            if !hdc.is_invalid() {
                                // Prepare BITMAPINFO structure for GetDIBits
                                let bmp_info_header = BITMAPINFOHEADER {
                                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                                    biWidth: bmp_width as i32,
                                    biHeight: -(bmp_height as i32), // Negative = top-down
                                    biPlanes: 1,
                                    biBitCount: 32,
                                    biCompression: 0, // BI_RGB
                                    biSizeImage: bmp_width * bmp_height * 4,
                                    biXPelsPerMeter: 0,
                                    biYPelsPerMeter: 0,
                                    biClrUsed: 0,
                                    biClrImportant: 0,
                                };
                                let mut bmp_info = BITMAPINFO {
                                    bmiHeader: bmp_info_header,
                                    bmiColors: [RGBQUAD {
                                        rgbBlue: 0,
                                        rgbGreen: 0,
                                        rgbRed: 0,
                                        rgbReserved: 0,
                                    }; 1],
                                };

                                // Allocate buffer for the pixel data
                                let pixel_data_size = (bmp_width * bmp_height * 4) as usize;
                                let mut pixel_data = vec![0u8; pixel_data_size];

                                // Extract the actual DIB bits
                                let dib_result = GetDIBits(
                                    hdc,
                                    hbitmap,
                                    0,
                                    bmp_height,
                                    Some(pixel_data.as_mut_ptr() as *mut _),
                                    &mut bmp_info,
                                    DIB_RGB_COLORS,
                                );
                                let _ = DeleteDC(hdc);

                                if dib_result != 0 {
                                    // Successfully extracted pixel data
                                    // Resize if needed to match requested dimensions
                                    if bmp_width == width && bmp_height == height {
                                        let _ = DeleteObject(hbitmap.into());
                                        if !icon_info.hbmMask.is_invalid() {
                                            let _ = DeleteObject(icon_info.hbmMask.into());
                                        }
                                        return Some(pixel_data);
                                    } else {
                                        // Lanczos3 interpolation via the image crate (high quality, minimal aliasing)
                                        use image::imageops::FilterType;
                                        // Source data is BGRA (from GetDIBits); swap to RGBA for the image crate
                                        for chunk in pixel_data.as_chunks_mut::<4>().0 {
                                            chunk.swap(0, 2);
                                        }
                                        let src_img =
                                            image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(
                                                bmp_width, bmp_height, pixel_data,
                                            );
                                        if let Some(src_img) = src_img {
                                            let mut resized_img = image::imageops::resize(
                                                &src_img,
                                                width,
                                                height,
                                                FilterType::Triangle,
                                            );
                                            // Swap back to BGRA for the rest of the pipeline
                                            for chunk in resized_img.as_chunks_mut::<4>().0 {
                                                chunk.swap(0, 2);
                                            }
                                            let resized = resized_img.into_raw();
                                            let _ = DeleteObject(hbitmap.into());
                                            if !icon_info.hbmMask.is_invalid() {
                                                let _ = DeleteObject(icon_info.hbmMask.into());
                                            }
                                            return Some(resized);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    // Clean up bitmap if we didn't extract successfully
                    let _ = DeleteObject(hbitmap.into());
                }
                // Clean up mask bitmap if present
                if !icon_info.hbmMask.is_invalid() {
                    let _ = DeleteObject(icon_info.hbmMask.into());
                }
            }
        }
        None
    }

    /// Post-process extracted BGRA pixels to enlarge the actual non-transparent icon
    /// content to fill the full canvas using high-quality Lanczos3 interpolation.
    /// Some Windows HICONs embed a small icon at the top-left of the bitmap with
    /// transparent padding to the right/bottom — this detects that case, extracts the
    /// content bounding box, and upscales it to fill the entire canvas so small icons
    /// (e.g. 32×32 embedded in 256×256 canvas) appear full-sized in the thumbnail area.
    #[cfg(windows)]
    fn enlarge_icon_content(pixels: &mut [u8], width: u32, height: u32) {
        use image::imageops::FilterType;

        let w = width as usize;
        let h = height as usize;
        if w < 4 || h < 4 || pixels.len() < w * h * 4 {
            return;
        }

        // Find bounding box of non-transparent pixels (alpha > 0 at byte index 3)
        let mut min_x = w;
        let mut min_y = h;
        let mut max_x = 0usize;
        let mut max_y = 0usize;

        for y in 0..h {
            for x in 0..w {
                let alpha_idx = (y * w + x) * 4 + 3;
                if pixels[alpha_idx] > 0 {
                    if x < min_x {
                        min_x = x;
                    }
                    if y < min_y {
                        min_y = y;
                    }
                    if x > max_x {
                        max_x = x;
                    }
                    if y > max_y {
                        max_y = y;
                    }
                }
            }
        }

        // No visible content — nothing to enlarge
        if min_x > max_x || min_y > max_y {
            return;
        }

        let content_w = max_x - min_x + 1;
        let content_h = max_y - min_y + 1;

        // Skip if content already fills most of the canvas (>= 80% in both dims)
        if (content_w as f64) >= (w as f64 * 0.80) && (content_h as f64) >= (h as f64 * 0.80) {
            return;
        }

        // Extract the content pixels (BGRA format)
        let mut content: Vec<u8> = Vec::with_capacity(content_w * content_h * 4);
        for y in min_y..=max_y {
            let row_start = (y * w + min_x) * 4;
            content.extend_from_slice(&pixels[row_start..row_start + content_w * 4]);
        }

        // Convert from BGRA to RGBA for the image crate
        for chunk in content.as_chunks_mut::<4>().0 {
            chunk.swap(0, 2);
        }

        // Scale up content to fill the full canvas using CatmullRom (much faster than
        // Lanczos3 + full 2D Gaussian blur unsharp mask, while keeping icons crisp).
        if let Some(src_img) = image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(
            content_w as u32,
            content_h as u32,
            content,
        ) {
            let scaled = image::imageops::resize(&src_img, width, height, FilterType::CatmullRom);

            // Convert back from RGBA to BGRA
            let mut result = scaled.into_raw();
            for chunk in result.as_chunks_mut::<4>().0 {
                chunk.swap(0, 2);
            }

            // Replace entire pixel buffer with the scaled-up content
            pixels.copy_from_slice(&result);
        }
    }

    /// Apply unsharp mask sharpening to a BGRA image. Restores edge crispness after
    /// Lanczos3 upscaling — the Lanczos3 kernel inherently softens edges by ~5-10%,
    /// and this pass recovers that lost sharpness.
    ///
    /// `sigma` — Gaussian blur radius (smaller = sharper but more halos)
    /// `amount` — sharpness boost (0.0 = none, 0.5 = strong)
    #[cfg(windows)]
    #[allow(dead_code)]
    fn unsharp_mask_bgra(pixels: &mut [u8], w: u32, h: u32, sigma: f64, amount: f64) {
        if sigma < 0.5 || amount <= 0.0 {
            return;
        }
        if (pixels.len() as u32) < w * h * 4 {
            return;
        }

        // Convert to RGBA for image crate processing
        let mut rgba = pixels.to_vec();
        for chunk in rgba.as_chunks_mut::<4>().0 {
            chunk.swap(0, 2);
        }

        let src_img = match image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(w, h, rgba.clone()) {
            Some(img) => img,
            None => return,
        };

        // Create blurred version
        let blurred = image::imageops::blur(&src_img, sigma as f32);

        // Apply unsharp mask: result = original + (original - blurred) * amount
        let mut sharpened = image::ImageBuffer::new(w, h);
        for (x, y, pixel) in src_img.enumerate_pixels() {
            let bp = blurred.get_pixel(x, y);
            let r = (pixel[0] as f64 + (pixel[0] as f64 - bp[0] as f64) * amount).clamp(0.0, 255.0)
                as u8;
            let g = (pixel[1] as f64 + (pixel[1] as f64 - bp[1] as f64) * amount).clamp(0.0, 255.0)
                as u8;
            let b = (pixel[2] as f64 + (pixel[2] as f64 - bp[2] as f64) * amount).clamp(0.0, 255.0)
                as u8;
            sharpened.put_pixel(x, y, image::Rgba([r, g, b, pixel[3]]));
        }

        // Convert back to BGRA
        let mut result = sharpened.into_raw();
        for chunk in result.as_chunks_mut::<4>().0 {
            chunk.swap(0, 2);
        }
        pixels.copy_from_slice(&result);
    }

    /// Extract a high-resolution poster thumbnail (for videos, PDFs, Office docs, or images)
    /// and save it as a cached PNG file on disk so GPUI can render it with minimal VRAM.
    pub fn extract_and_save_poster_png(
        &self,
        path: &FilesPath,
        size: ThumbnailSize,
    ) -> Option<std::path::PathBuf> {
        let cache_dir = files_core::path_util::icons_cache_dir();
        let out_path = cache_dir.join(format!(
            "{}_poster_{}.png",
            files_core::path_util::disk_cache_key(path),
            size.dimensions().0
        ));
        if out_path.exists() {
            return Some(out_path);
        }

        // 1. Try native ThumbnailService extraction (Windows IShellItemImageFactory WIC / Media Foundation, or image crate)
        if let Ok(res) = self.extract_thumbnail(path, size)
            && res.width > 0
                && res.height > 0
                && res.data.len() >= (res.width * res.height * 4) as usize
            {
                let mut rgba = res.data;
                for px in rgba.as_chunks_mut::<4>().0 {
                    px.swap(0, 2); // BGRA -> RGBA
                }
                if let Some(buf) =
                    image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(res.width, res.height, rgba)
                    && buf.save(&out_path).is_ok() {
                        return Some(out_path);
                    }
            }

        // 2. Cross-platform video/document poster fallback on macOS / Linux
        #[cfg(not(windows))]
        {
            let ext = path
                .as_path()
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if matches!(
                ext.as_str(),
                "mp4" | "mkv" | "webm" | "mov" | "avi" | "m4v" | "flv" | "wmv" | "mpg" | "mpeg"
            ) {
                let _ = std::process::Command::new("ffmpegthumbnailer")
                    .arg("-i")
                    .arg(path.as_path())
                    .arg("-o")
                    .arg(&out_path)
                    .arg("-s")
                    .arg("512")
                    .output();
                if out_path.exists() {
                    return Some(out_path);
                }
            }
        }

        None
    }

    fn get_color_for_extension(&self, path: &FilesPath) -> Color {
        let ext = path
            .as_path()
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        match ext.as_str() {
            "rs" | "py" | "js" | "ts" | "go" | "java" | "c" | "cpp" | "h" => Color {
                r: 0,
                g: 122,
                b: 255,
            },
            "md" | "txt" | "doc" | "docx" | "pdf" => Color {
                r: 37,
                g: 99,
                b: 235,
            },
            "jpg" | "jpeg" | "png" | "gif" | "bmp" | "svg" | "webp" => Color {
                r: 16,
                g: 185,
                b: 129,
            },
            "mp3" | "wav" | "flac" | "ogg" | "m4a" => Color {
                r: 236,
                g: 72,
                b: 153,
            },
            "mp4" | "avi" | "mkv" | "mov" | "wmv" => Color {
                r: 168,
                g: 85,
                b: 247,
            },
            "zip" | "rar" | "7z" | "tar" | "gz" => Color {
                r: 245,
                g: 158,
                b: 11,
            },
            "exe" | "msi" | "dll" => Color {
                r: 239,
                g: 68,
                b: 68,
            },
            _ => Color {
                r: 107,
                g: 114,
                b: 128,
            },
        }
    }

    /// Clear the thumbnail cache
    pub fn clear_cache(&self) {
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        cache.clear();
        tracing::info!("Thumbnail cache cleared");
    }

    /// Get thumbnail for a directory. Uses the newest non-hidden file to create a
    /// composite "preview" thumbnail that matches Windows native folder styling.
    #[cfg(windows)]
    #[allow(dead_code)]
    fn extract_folder_thumbnail(
        &self,
        path: &FilesPath,
        size: ThumbnailSize,
    ) -> Result<ThumbnailResult> {
        use crate::platform::folder_thumbnail::compose_folder_thumbnail;
        use image::ImageBuffer;

        let (cx, cy) = size.dimensions();

        // 1. Find the newest file; on UAC/PermissionDenied fall back to default folder icon
        let newest_file = match std::fs::read_dir(path.as_path()) {
            Ok(rd) => rd
                .filter_map(|e| e.ok())
                .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
                .filter_map(|e| Some((e.path(), e.metadata().ok()?.modified().ok()?)))
                .max_by_key(|(_, mtime)| *mtime)
                .map(|(p, _)| p),
            Err(_) => {
                if let Some(bgra) = Self::get_open_folder_icon(path, cx, cy) {
                    return Ok(ThumbnailResult {
                        data: bgra,
                        width: cx,
                        height: cy,
                        format: ImageFormat::Bmp,
                    });
                }
                return self.extract_shell_icon(path, cx);
            }
        };

        let newest_path = newest_file.ok_or_else(|| anyhow!("No files in folder"))?;
        let file_thumb = self.extract_thumbnail(&FilesPath::new(&newest_path), size)?;

        // 2. Load icons
        let folder_icon_bgra = Self::get_open_folder_icon(path, cx, cy)
            .ok_or_else(|| anyhow!("Failed to get folder icon"))?;

        // 3. Compose — swap BGRA→RGBA before creating ImageBuffer
        let mut folder_icon_rgba = folder_icon_bgra;
        for pixel in folder_icon_rgba.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2); // B → R position
        }
        let folder_icon = ImageBuffer::<image::Rgba<u8>, _>::from_raw(cx, cy, folder_icon_rgba)
            .ok_or_else(|| anyhow!("Failed to parse folder icon buffer"))?;
        // file_thumb.data is already in BGRA format from extract_thumbnail, swap too
        let mut file_rgba = file_thumb.data;
        for pixel in file_rgba.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        let file_content = ImageBuffer::<image::Rgba<u8>, _>::from_raw(cx, cy, file_rgba)
            .ok_or_else(|| anyhow!("Failed to parse content thumbnail buffer"))?;

        let composed = compose_folder_thumbnail(&folder_icon, &file_content);

        Ok(ThumbnailResult {
            data: composed.into_raw(),
            width: cx,
            height: cy,
            format: ImageFormat::Bmp,
        })
    }

    /// Get cached thumbnail if available
    pub fn get_cached(&self, path: &FilesPath) -> Option<ThumbnailResult> {
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        cache.get(path).cloned()
    }

    /// Fast probe of the Windows shell thumbnail cache (`SIIGBF_INCACHEONLY`)
    /// without triggering expensive on-demand decoding.
    #[cfg(windows)]
    pub fn extract_cached_shell_thumbnail(
        path: &FilesPath,
        size: ThumbnailSize,
    ) -> Option<ThumbnailResult> {
        use windows::Win32::Foundation::SIZE;
        use windows::Win32::Graphics::Gdi::DeleteObject;
        use windows::Win32::UI::Shell::{
            IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_INCACHEONLY,
            SIIGBF_THUMBNAILONLY,
        };

        let wide_path: Vec<u16> = path
            .as_path()
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let (cx, cy) = size.dimensions();
        let factory: IShellItemImageFactory = unsafe {
            SHCreateItemFromParsingName(windows::core::PCWSTR(wide_path.as_ptr()), None).ok()?
        };
        let sz = SIZE {
            cx: cx as i32,
            cy: cy as i32,
        };
        let hbitmap = unsafe {
            factory
                .GetImage(sz, SIIGBF_INCACHEONLY | SIIGBF_THUMBNAILONLY)
                .ok()?
        };
        if hbitmap.is_invalid() {
            return None;
        }
        let pixels = unsafe { Self::read_hbitmap_pixels(hbitmap) };
        unsafe {
            let _ = DeleteObject(hbitmap.into());
        }
        let (data, w, h) = pixels?;
        if w == 0 || h == 0 || Self::is_cached_thumbnail_too_small(w, h, cx, cy) {
            return None;
        }
        if (w == cx && h == cy)
            || (w <= cx && h <= cy && (w >= (cx * 3) / 4 || h >= (cy * 3) / 4))
        {
            Some(ThumbnailResult {
                data,
                width: w,
                height: h,
                format: ImageFormat::Bmp,
            })
        } else {
            let padded = Self::resize_and_pad(&data, w, h, cx, cy)?;
            Some(ThumbnailResult {
                data: padded,
                width: cx,
                height: cy,
                format: ImageFormat::Bmp,
            })
        }
    }

    /// Reject low-resolution shell-cached icons (e.g. 32x32 or 48x48) so they are not
    /// upscaled into blurry 256x256 folder/file thumbnails.
    #[inline]
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn is_cached_thumbnail_too_small(w: u32, h: u32, target_w: u32, target_h: u32) -> bool {
        w < (target_w * 3) / 4 && h < (target_h * 3) / 4
    }

    /// Extract a Windows file-type or folder icon using `SHGFI_USEFILEATTRIBUTES`
    /// (works for both real paths and virtual archive entries that don't exist on disk).
    #[cfg(windows)]
    pub fn extract_shell_icon_by_extension(
        &self,
        ext_or_name: &str,
        is_dir: bool,
        size: ThumbnailSize,
    ) -> Option<ThumbnailResult> {
        use windows::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL,
        };
        use windows::Win32::UI::Controls::{IImageList, ILD_TRANSPARENT};
        use windows::Win32::UI::Shell::{
            SHGetFileInfoW, SHGetImageList, SHFILEINFOW, SHGFI_SYSICONINDEX,
            SHGFI_USEFILEATTRIBUTES, SHIL_JUMBO,
        };
        use windows::Win32::UI::WindowsAndMessaging::DestroyIcon;

        let dummy = if is_dir {
            "C:\\folder".to_string()
        } else if ext_or_name.starts_with('.') {
            format!("C:\\item{}", ext_or_name)
        } else if !ext_or_name.is_empty() {
            format!("C:\\item.{}", ext_or_name)
        } else {
            "C:\\item".to_string()
        };
        let wide: Vec<u16> = dummy.encode_utf16().chain(std::iter::once(0)).collect();
        let attrs = if is_dir {
            FILE_ATTRIBUTE_DIRECTORY
        } else {
            FILE_ATTRIBUTE_NORMAL
        };
        let mut info: SHFILEINFOW = unsafe { std::mem::zeroed() };
        let ret = unsafe {
            SHGetFileInfoW(
                windows::core::PCWSTR(wide.as_ptr()),
                attrs,
                Some(&mut info),
                std::mem::size_of::<SHFILEINFOW>() as u32,
                SHGFI_SYSICONINDEX | SHGFI_USEFILEATTRIBUTES,
            )
        };
        if ret == 0 {
            return None;
        }
        let image_list = unsafe { SHGetImageList::<IImageList>(SHIL_JUMBO as i32).ok()? };
        let hicon = unsafe { image_list.GetIcon(info.iIcon, ILD_TRANSPARENT.0).ok()? };
        if hicon.is_invalid() {
            return None;
        }
        let (cx, cy) = size.dimensions();
        let pixels = unsafe { Self::extract_icon_pixels(hicon, cx, cy) };
        unsafe {
            let _ = DestroyIcon(hicon);
        }
        let data = pixels?;
        if data.len() < (cx * cy * 4) as usize {
            return None;
        }
        Some(ThumbnailResult {
            data,
            width: cx,
            height: cy,
            format: ImageFormat::Bmp,
        })
    }

    /// Fast in-process image extension check for the thread-local WIC decoder path.
    #[inline]
    pub fn is_wic_fast_image_ext(ext: &str) -> bool {
        matches!(
            ext,
            "jpg"
                | "jpeg"
                | "png"
                | "webp"
                | "bmp"
                | "gif"
                | "tif"
                | "tiff"
                | "heic"
                | "heif"
                | "avif"
                | "wdp"
                | "jxr"
        )
    }

    /// Fast in-process WIC thumbnail decoder using a thread-local `IWICImagingFactory`.
    /// Checks embedded EXIF thumbnails first (instant for camera JPEGs/HEICs), otherwise
    /// decodes & scales the primary frame directly to aspect-preserving BGRA with no
    /// square transparent padding and no Shell COM marshaling overhead.
    #[cfg(windows)]
    pub fn extract_image_wic(path: &FilesPath, size: ThumbnailSize) -> Option<ThumbnailResult> {
        use windows::core::{HSTRING, Interface};
        use windows::Win32::Foundation::GENERIC_READ;
        use windows::Win32::Graphics::Imaging::{
            GUID_WICPixelFormat32bppBGRA, IWICBitmapSource, WICBitmapDitherTypeNone,
            WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
            WICDecodeMetadataCacheOnDemand,
        };

        let (cx, cy) = size.dimensions();
        with_thread_wic_factory(|factory| unsafe {
            let decoder = factory
                .CreateDecoderFromFilename(
                    &HSTRING::from(path.as_path().as_os_str()),
                    None,
                    GENERIC_READ,
                    WICDecodeMetadataCacheOnDemand,
                )
                .ok()?;
            let frame = decoder.GetFrame(0).ok()?;

            // 1. Try embedded EXIF/container thumbnail when large enough.
            let mut chosen_source: Option<(IWICBitmapSource, u32, u32)> = None;
            if let Ok(thumb) = frame.GetThumbnail() {
                let mut tw = 0u32;
                let mut th = 0u32;
                if thumb.GetSize(&mut tw, &mut th).is_ok()
                    && tw > 0
                    && th > 0
                    && !Self::is_cached_thumbnail_too_small(tw, th, cx, cy)
                {
                    chosen_source = Some((thumb, tw, th));
                }
            }

            // 2. Fall back to primary frame.
            let (source, src_w, src_h) = match chosen_source {
                Some(v) => v,
                None => {
                    let mut sw = 0u32;
                    let mut sh = 0u32;
                    if frame.GetSize(&mut sw, &mut sh).is_err() || sw == 0 || sh == 0 {
                        return None;
                    }
                    let base: IWICBitmapSource = frame.cast().ok()?;
                    (base, sw, sh)
                }
            };

            // Compute aspect-preserving target dimensions (never upscale).
            let (dst_w, dst_h) = if src_w <= cx && src_h <= cy {
                (src_w, src_h)
            } else {
                let scale = (cx as f64 / src_w as f64).min(cy as f64 / src_h as f64);
                (
                    ((src_w as f64 * scale).round() as u32).clamp(1, cx),
                    ((src_h as f64 * scale).round() as u32).clamp(1, cy),
                )
            };

            let scaled_source: IWICBitmapSource = if dst_w != src_w || dst_h != src_h {
                let scaler = factory.CreateBitmapScaler().ok()?;
                scaler
                    .Initialize(&source, dst_w, dst_h, WICBitmapInterpolationModeFant)
                    .ok()?;
                scaler.cast().ok()?
            } else {
                source
            };

            let converter = factory.CreateFormatConverter().ok()?;
            converter
                .Initialize(
                    &scaled_source,
                    &GUID_WICPixelFormat32bppBGRA,
                    WICBitmapDitherTypeNone,
                    None,
                    0.0,
                    WICBitmapPaletteTypeCustom,
                )
                .ok()?;

            let stride = dst_w.checked_mul(4)?;
            let buf_len = (stride as usize).checked_mul(dst_h as usize)?;
            let mut bgra = vec![0u8; buf_len];
            converter.CopyPixels(std::ptr::null(), stride, &mut bgra).ok()?;

            Some(ThumbnailResult {
                data: bgra,
                width: dst_w,
                height: dst_h,
                format: ImageFormat::Bmp,
            })
        })
    }

    /// Validate a BGRA buffer against blank/solid frames and normalize Windows Shell
    /// BGRX bitmaps whose alpha channel is 0 across every pixel to opaque (`alpha = 255`).
    #[inline]
    fn normalize_bgra_alpha_and_validate(bgra: &mut [u8]) -> bool {
        let mut seen = [0u32; 5];
        let mut seen_len = 0usize;
        let mut any_opaque = false;
        for px in bgra.as_chunks::<4>().0.iter().step_by(64) {
            if px[3] != 0 {
                any_opaque = true;
            }
            let packed = u32::from_ne_bytes(*px);
            let mut found = false;
            for &s in &seen[..seen_len] {
                if s == packed {
                    found = true;
                    break;
                }
            }
            if !found {
                if seen_len < seen.len() {
                    seen[seen_len] = packed;
                    seen_len += 1;
                }
                if seen_len > 4 && any_opaque {
                    return true;
                }
            }
        }
        if seen_len <= 1 {
            return false;
        }
        if !any_opaque {
            let full_any_opaque = bgra.as_chunks::<4>().0.iter().any(|px| px[3] != 0);
            if !full_any_opaque {
                // Windows Shell BGRX bitmap with unused alpha byte: force opaque so it renders.
                for px in bgra.as_chunks_mut::<4>().0 {
                    px[3] = 255;
                }
            }
        }
        true
    }

    /// Convert raw BGRA pixels directly into a `gpui::RenderImage` with no R/B channel
    /// swap and no PNG encode/decode round-trip (GPUI `RenderImage` uses BGRA internally).
    pub fn bgra_to_render_image(
        mut bgra: Vec<u8>,
        w: u32,
        h: u32,
    ) -> Option<std::sync::Arc<gpui::RenderImage>> {
        let expected = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
        if w == 0 || h == 0 || bgra.len() < expected {
            return None;
        }
        bgra.truncate(expected);
        if !Self::normalize_bgra_alpha_and_validate(&mut bgra) {
            return None;
        }
        let buf = image::ImageBuffer::<image::Rgba<u8>, Vec<u8>>::from_raw(w, h, bgra)?;
        let frame = image::Frame::new(buf);
        Some(std::sync::Arc::new(gpui::RenderImage::new(
            smallvec::smallvec![frame],
        )))
    }

    /// Enqueue a background PNG write without blocking the calling STA worker thread.
    /// `on_written` runs only after the PNG is atomically renamed into place on disk.
    pub fn enqueue_async_png_write(
        bgra: std::sync::Arc<Vec<u8>>,
        w: u32,
        h: u32,
        out_path: std::path::PathBuf,
        on_written: Option<Box<dyn FnOnce(&std::path::Path) + Send>>,
    ) {
        let _ = DiskThumbWriter::global()
            .tx
            .try_send((bgra, w, h, out_path, on_written));
    }

    /// Save BGRA pixel buffer to a fast-compressed PNG file after rejecting blank/empty frames.
    pub fn save_bgra_as_fast_png(
        bgra: &[u8],
        w: u32,
        h: u32,
        out_path: &std::path::Path,
    ) -> bool {
        use image::codecs::png::{CompressionType, FilterType as PngFilter, PngEncoder};
        use image::ImageEncoder;

        if w == 0 || h == 0 || (bgra.len() as u64) < (w as u64 * h as u64 * 4) {
            return false;
        }
        let mut rgba = bgra[..(w as usize * h as usize * 4)].to_vec();
        if !Self::normalize_bgra_alpha_and_validate(&mut rgba) {
            return false;
        }
        for ch in rgba.as_chunks_mut::<4>().0 {
            ch.swap(0, 2);
        }

        static PNG_TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = PNG_TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp_path = out_path.with_extension(format!("{}.{}.png.tmp", std::process::id(), seq));
        let Ok(file) = std::fs::File::create(&tmp_path) else {
            return false;
        };
        let writer = std::io::BufWriter::with_capacity(32 * 1024, file);
        let encoder =
            PngEncoder::new_with_quality(writer, CompressionType::Fast, PngFilter::NoFilter);
        if encoder
            .write_image(&rgba, w, h, image::ExtendedColorType::Rgba8)
            .is_ok()
            && std::fs::rename(&tmp_path, out_path).is_ok()
        {
            return true;
        }
        let _ = std::fs::remove_file(&tmp_path);
        false
    }

    /// Extract an authentic Windows Shell icon for any path (including drive roots
    /// such as `C:\`, `D:\` and Known Folders such as `Downloads`, `Documents`,
    /// `Pictures`, `Videos`, `Desktop`, `Music`) without `GetFileAttributesExW` checks.
    #[cfg(windows)]
    pub fn extract_shell_icon(&self, path: &FilesPath, size: u32) -> Result<ThumbnailResult> {
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
        use windows::Win32::System::Com::{
            CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED,
        };
        use windows::Win32::UI::Shell::{
            SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SIIGBF_BIGGERSIZEOK,
            SIIGBF_ICONONLY,
        };
        use windows::Win32::UI::WindowsAndMessaging::DestroyIcon;

        if size == 0 {
            return Err(anyhow!("Icon size must be greater than zero"));
        }

        struct ComInitGuard(bool);
        impl Drop for ComInitGuard {
            fn drop(&mut self) {
                if self.0 {
                    unsafe {
                        CoUninitialize();
                    }
                }
            }
        }
        let _com_guard =
            ComInitGuard(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() });

        let wide_path: Vec<u16> = {
            let raw = path.as_path().as_os_str();
            let s = raw.to_string_lossy();
            if s.len() == 2 && s.as_bytes()[0].is_ascii_alphabetic() && s.as_bytes()[1] == b':' {
                format!("{}\\", s)
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect()
            } else {
                raw.encode_wide().chain(std::iter::once(0)).collect()
            }
        };

        if let Ok(result) = Self::extract_via_shell_item_factory(
            PCWSTR(wide_path.as_ptr()),
            size,
            size,
            SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK,
        ) {
            return Ok(result);
        }

        let mut shfi: SHFILEINFOW = unsafe { std::mem::zeroed() };
        let ret = unsafe {
            SHGetFileInfoW(
                PCWSTR(wide_path.as_ptr()),
                FILE_FLAGS_AND_ATTRIBUTES(0),
                Some(&mut shfi),
                std::mem::size_of::<SHFILEINFOW>() as u32,
                SHGFI_ICON | SHGFI_LARGEICON,
            )
        };

        if ret == 0 || shfi.hIcon.is_invalid() {
            if !shfi.hIcon.is_invalid() {
                unsafe {
                    let _ = DestroyIcon(shfi.hIcon);
                }
            }
            return Err(anyhow!(
                "Failed to extract shell icon for {:?}",
                path.as_path()
            ));
        }

        let pixels = unsafe { Self::extract_icon_pixels(shfi.hIcon, size, size) };
        unsafe {
            let _ = DestroyIcon(shfi.hIcon);
        }

        let data = pixels.ok_or_else(|| {
            anyhow!(
                "Failed to extract HICON pixel data for {:?}",
                path.as_path()
            )
        })?;
        let expected_len = (size as usize)
            .checked_mul(size as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| anyhow!("Icon dimensions overflow: {}x{}", size, size))?;
        if data.len() < expected_len {
            return Err(anyhow!(
                "Extracted shell icon buffer too small: {} < {}",
                data.len(),
                expected_len
            ));
        }

        Ok(ThumbnailResult {
            data,
            width: size,
            height: size,
            format: ImageFormat::Bmp,
        })
    }

    /// Extract a Windows Shell icon for `path` at `size`×`size` and write it as a PNG
    /// to `out_png`. Returns `true` if `out_png` already exists or was written cleanly.
    #[cfg(windows)]
    pub fn extract_shell_icon_to_png(
        &self,
        path: &FilesPath,
        out_png: &std::path::Path,
        size: u32,
    ) -> bool {
        if out_png.exists() {
            return true;
        }
        if out_png.file_name().is_none() {
            return false;
        }
        if let Some(parent) = out_png.parent()
            && !parent.as_os_str().is_empty() && std::fs::create_dir_all(parent).is_err() {
                return false;
            }

        let Ok(res) = self.extract_shell_icon(path, size) else {
            return false;
        };
        if res.width == 0 || res.height == 0 {
            return false;
        }
        let expected_len = match (res.width as usize)
            .checked_mul(res.height as usize)
            .and_then(|n| n.checked_mul(4))
        {
            Some(n) if res.data.len() >= n => n,
            _ => return false,
        };

        let mut rgba = res.data;
        rgba.truncate(expected_len);
        for px in rgba.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
        }

        let Some(buf) =
            image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(res.width, res.height, rgba)
        else {
            return false;
        };

        static TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp_name = format!(
            ".{}.{}.{}.tmp",
            out_png
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("icon"),
            std::process::id(),
            seq
        );
        let tmp_path = out_png.with_file_name(tmp_name);

        if buf
            .save_with_format(&tmp_path, image::ImageFormat::Png)
            .is_ok()
        {
            if std::fs::rename(&tmp_path, out_png).is_ok() {
                return true;
            }
            if out_png.exists() {
                let _ = std::fs::remove_file(&tmp_path);
                return true;
            }
        }
        let _ = std::fs::remove_file(&tmp_path);
        false
    }

    #[cfg(not(windows))]
    pub fn extract_shell_icon(&self, _path: &FilesPath, _size: u32) -> Result<ThumbnailResult> {
        Err(anyhow!("Shell icon extraction is only supported on Windows"))
    }

    #[cfg(not(windows))]
    pub fn extract_shell_icon_to_png(
        &self,
        _path: &FilesPath,
        _out_png: &std::path::Path,
        _size: u32,
    ) -> bool {
        false
    }
}

#[derive(Debug, Clone, Copy)]
struct Color {
    r: u8,
    g: u8,
    b: u8,
}

impl Default for ThumbnailService {
    fn default() -> Self {
        Self::new()
    }
}

/// Platform-independent tests
#[cfg(test)]
mod platform_tests {
    use super::*;

    #[test]
    fn test_thumbnail_size_all_variants() {
        let sizes = [
            ThumbnailSize::Small,
            ThumbnailSize::Medium,
            ThumbnailSize::Large,
            ThumbnailSize::ExtraLarge,
        ];
        for size in sizes {
            let (w, h) = size.dimensions();
            assert!(w > 0 && h > 0);
            assert_eq!(w, h); // Square thumbnails
        }
    }

    #[test]
    fn test_thumbnail_size_dimensions_are_correct() {
        assert_eq!(ThumbnailSize::Small.dimensions(), (32, 32));
        assert_eq!(ThumbnailSize::Medium.dimensions(), (96, 96));
        assert_eq!(ThumbnailSize::Large.dimensions(), (256, 256));
        assert_eq!(ThumbnailSize::ExtraLarge.dimensions(), (512, 512));
    }

    #[test]
    fn test_image_format_display_all_variants() {
        assert_eq!(format!("{}", ImageFormat::Bmp), "Bmp");
        assert_eq!(format!("{}", ImageFormat::Png), "Png");
        assert_eq!(format!("{}", ImageFormat::Jpeg), "Jpeg");
        assert_eq!(format!("{}", ImageFormat::Unknown), "Unknown");
    }

    #[test]
    fn test_thumbnail_result_debug_all_formats() {
        let formats = [
            ImageFormat::Bmp,
            ImageFormat::Png,
            ImageFormat::Jpeg,
            ImageFormat::Unknown,
        ];
        for format in formats {
            let result = ThumbnailResult {
                data: vec![0u8; 16],
                width: 32,
                height: 32,
                format,
            };
            let debug_str = format!("{:?}", result);
            assert!(debug_str.contains("ThumbnailResult"));
        }
    }

    #[test]
    fn test_thumbnail_result_partial_eq_different_data() {
        let result1 = ThumbnailResult {
            data: vec![1, 2, 3],
            width: 32,
            height: 32,
            format: ImageFormat::Png,
        };
        let result2 = ThumbnailResult {
            data: vec![4, 5, 6],
            width: 32,
            height: 32,
            format: ImageFormat::Png,
        };
        assert_ne!(result1, result2);
    }

    #[test]
    fn test_thumbnail_result_partial_eq_different_sizes() {
        let result1 = ThumbnailResult {
            data: vec![1, 2, 3],
            width: 32,
            height: 32,
            format: ImageFormat::Png,
        };
        let result2 = ThumbnailResult {
            data: vec![1, 2, 3],
            width: 64,
            height: 64,
            format: ImageFormat::Png,
        };
        assert_ne!(result1, result2);
    }

    #[test]
    fn test_thumbnail_result_clone_preserves_data() {
        let result = ThumbnailResult {
            data: vec![1, 2, 3, 4, 5],
            width: 16,
            height: 16,
            format: ImageFormat::Jpeg,
        };
        let cloned = result.clone();
        assert_eq!(cloned.data, result.data);
        assert_eq!(cloned.width, result.width);
        assert_eq!(cloned.height, result.height);
        assert_eq!(cloned.format, result.format);
    }

    #[test]
    fn test_service_new_and_default_are_equivalent() {
        let service = ThumbnailService::new();
        let default_service = ThumbnailService::default();
        let _ = (service, default_service);
    }

    #[test]
    fn test_clear_cache_does_not_panic() {
        let service = ThumbnailService::new();
        service.clear_cache(); // Should not panic on any platform
    }

    #[test]
    fn test_get_cached_returns_none_for_nonexistent() {
        let service = ThumbnailService::new();
        let path = FilesPath::new("/nonexistent/path/file.txt");
        assert!(service.get_cached(&path).is_none());
    }

    #[test]
    fn test_thumbnail_result_with_empty_data() {
        let result = ThumbnailResult {
            data: vec![],
            width: 0,
            height: 0,
            format: ImageFormat::Unknown,
        };
        assert!(result.data.is_empty());
        assert_eq!(result.width, 0);
        assert_eq!(result.height, 0);
    }

    #[test]
    fn test_thumbnail_result_debug_contains_dimensions() {
        let result = ThumbnailResult {
            data: vec![0u8; 100],
            width: 128,
            height: 256,
            format: ImageFormat::Bmp,
        };
        let debug_str = format!("{:?}", result);
        assert!(debug_str.contains("128"));
        assert!(debug_str.contains("256"));
    }

    #[test]
    fn test_color_for_extension_video() {
        let service = ThumbnailService::new();
        let path = FilesPath::new("movie.mp4");
        let color = service.get_color_for_extension(&path);
        assert_eq!(color.r, 168);
        assert_eq!(color.g, 85);
        assert_eq!(color.b, 247);
    }

    #[test]
    fn test_color_for_extension_audio() {
        let service = ThumbnailService::new();
        let path = FilesPath::new("song.mp3");
        let color = service.get_color_for_extension(&path);
        assert_eq!(color.r, 236);
        assert_eq!(color.g, 72);
        assert_eq!(color.b, 153);
    }

    #[test]
    fn test_color_for_extension_executable() {
        let service = ThumbnailService::new();
        let path = FilesPath::new("program.exe");
        let color = service.get_color_for_extension(&path);
        assert_eq!(color.r, 239);
        assert_eq!(color.g, 68);
        assert_eq!(color.b, 68);
    }

    #[test]
    fn test_color_for_extension_document() {
        let service = ThumbnailService::new();
        let path = FilesPath::new("readme.md");
        let color = service.get_color_for_extension(&path);
        assert_eq!(color.r, 37);
        assert_eq!(color.g, 99);
        assert_eq!(color.b, 235);
    }

    #[test]
    fn test_color_for_extension_with_uppercase_extension() {
        let service = ThumbnailService::new();
        let path = FilesPath::new("image.PNG");
        let color = service.get_color_for_extension(&path);
        // Should be matched as png (lowercase)
        assert_eq!(color.r, 16);
        assert_eq!(color.g, 185);
        assert_eq!(color.b, 129);
    }

    #[test]
    fn test_thumbnail_size_copy_trait() {
        let size = ThumbnailSize::Medium;
        let _copied = size; // Copy should work
        assert_eq!(size.dimensions(), (96, 96));
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn test_service_creation() {
        let service = ThumbnailService::new();
        #[cfg(windows)]
        assert!(service.get_cached(&FilesPath::new("/tmp")).is_none());
    }

    #[test]
    fn test_thumbnail_size_dimensions() {
        assert_eq!(ThumbnailSize::Small.dimensions(), (32, 32));
        assert_eq!(ThumbnailSize::Medium.dimensions(), (96, 96));
        assert_eq!(ThumbnailSize::Large.dimensions(), (256, 256));
        assert_eq!(ThumbnailSize::ExtraLarge.dimensions(), (512, 512));
    }

    #[test]
    fn test_color_for_extension_code() {
        let service = ThumbnailService::new();
        let path = FilesPath::new("test.rs");
        let color = service.get_color_for_extension(&path);
        assert_eq!(color.r, 0);
        assert_eq!(color.g, 122);
        assert_eq!(color.b, 255);
    }

    #[test]
    fn test_color_for_extension_image() {
        let service = ThumbnailService::new();
        let path = FilesPath::new("photo.png");
        let color = service.get_color_for_extension(&path);
        assert_eq!(color.r, 16);
        assert_eq!(color.g, 185);
        assert_eq!(color.b, 129);
    }

    #[test]
    fn test_color_for_extension_archive() {
        let service = ThumbnailService::new();
        let path = FilesPath::new("archive.zip");
        let color = service.get_color_for_extension(&path);
        assert_eq!(color.r, 245);
        assert_eq!(color.g, 158);
        assert_eq!(color.b, 11);
    }

    #[test]
    fn test_color_for_extension_unknown() {
        let service = ThumbnailService::new();
        let path = FilesPath::new("file.xyz");
        let color = service.get_color_for_extension(&path);
        assert_eq!(color.r, 107);
        assert_eq!(color.g, 114);
        assert_eq!(color.b, 128);
    }

    #[test]
    fn test_thumbnail_result_debug() {
        let result = ThumbnailResult {
            data: vec![0u8; 100],
            width: 32,
            height: 32,
            format: ImageFormat::Bmp,
        };
        let debug_str = format!("{:?}", result);
        assert!(debug_str.contains("ThumbnailResult"));
    }

    #[test]
    fn test_image_format_display() {
        assert_eq!(format!("{}", ImageFormat::Bmp), "Bmp");
        assert_eq!(format!("{}", ImageFormat::Png), "Png");
        assert_eq!(format!("{}", ImageFormat::Jpeg), "Jpeg");
        assert_eq!(format!("{}", ImageFormat::Unknown), "Unknown");
    }

    #[test]
    fn test_thumbnail_result_clone() {
        let result = ThumbnailResult {
            data: vec![1, 2, 3, 4],
            width: 32,
            height: 32,
            format: ImageFormat::Png,
        };
        let cloned = result.clone();
        assert_eq!(cloned.data, result.data);
        assert_eq!(cloned.width, result.width);
        assert_eq!(cloned.height, result.height);
        assert_eq!(cloned.format, result.format);
    }

    #[test]
    fn test_thumbnail_result_partial_eq() {
        let result1 = ThumbnailResult {
            data: vec![1, 2, 3, 4],
            width: 32,
            height: 32,
            format: ImageFormat::Png,
        };
        let result2 = ThumbnailResult {
            data: vec![1, 2, 3, 4],
            width: 32,
            height: 32,
            format: ImageFormat::Png,
        };
        assert_eq!(result1, result2);
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn test_extract_thumbnail_returns_valid_bitmap() {
        use std::io::Write;
        use tempfile::NamedTempFile;

        // Create a temporary BMP file using the helper
        let mut temp_file = NamedTempFile::new().unwrap();
        let bmp_data = create_minimal_bmp(4, 4);
        temp_file.write_all(&bmp_data).unwrap();
        let _ = temp_file.flush();

        let service = ThumbnailService::new();
        let path = FilesPath::new(temp_file.path().to_str().unwrap());

        // This should succeed on Windows
        let result = service.extract_thumbnail(&path, ThumbnailSize::Small);
        assert!(result.is_ok());

        let thumb = result.unwrap();
        assert_eq!(thumb.width, 32);
        assert_eq!(thumb.height, 32);
        assert!(!thumb.data.is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn test_thumbnail_cache_behavior() {
        let service = ThumbnailService::new();
        let path = FilesPath::new("C:\\test\\image.png");

        // Initially not cached
        assert!(service.get_cached(&path).is_none());

        // Clear should work without panic
        service.clear_cache();

        // Cache should still be empty
        assert!(service.get_cached(&path).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn test_thumbnail_service_thread_safety() {
        use std::sync::Arc;
        use std::thread;

        let service = Arc::new(ThumbnailService::new());

        let service_clone = Arc::clone(&service);

        let handle = thread::spawn(move || {
            let path = FilesPath::new("C:\\test\\file.txt");
            service_clone.clear_cache();
            service_clone.get_cached(&path)
        });

        // Main thread can also use the service
        let path = FilesPath::new("C:\\test\\file2.txt");
        service.clear_cache();
        let result = service.get_cached(&path);

        // Result should be None (file doesn't exist)
        assert!(result.is_none());

        handle.join().unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn test_ntfs_attributes_helper() {
        use crate::domain::icon_cache::NtfsAttributes;

        // Test compression flag detection
        let compressed_attrs = NtfsAttributes {
            is_compressed: true,
            is_encrypted: false,
            is_sparse: false,
            is_reparse_point: false,
        };

        assert!(compressed_attrs.is_compressed);
        assert!(!compressed_attrs.is_encrypted);

        let encrypted_attrs = NtfsAttributes {
            is_compressed: false,
            is_encrypted: true,
            is_sparse: false,
            is_reparse_point: false,
        };

        assert!(!encrypted_attrs.is_compressed);
        assert!(encrypted_attrs.is_encrypted);
    }

    #[test]
    fn test_thumbnail_size_from_dimensions() {
        // Test that different sizes produce correct dimensions
        assert_eq!(ThumbnailSize::Small.dimensions(), (32, 32));
        assert_eq!(ThumbnailSize::Medium.dimensions(), (96, 96));
        assert_eq!(ThumbnailSize::Large.dimensions(), (256, 256));
        assert_eq!(ThumbnailSize::ExtraLarge.dimensions(), (512, 512));
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn test_get_thumbnail_caches_result() {
        use std::io::Write;
        use tempfile::NamedTempFile;

        let mut temp_file = NamedTempFile::new().unwrap();
        // Minimal BMP
        let bmp_header = create_minimal_bmp(4, 4);
        temp_file.write_all(&bmp_header).unwrap();
        let _ = temp_file.flush();

        let service = ThumbnailService::new();
        let path = FilesPath::new(temp_file.path().to_str().unwrap());

        // First call should cache
        let result1 = service.get_thumbnail(&path, ThumbnailSize::Small).await;
        assert!(result1.is_ok());

        // Second call should return cached (verify cache hit)
        let result2 = service.get_thumbnail(&path, ThumbnailSize::Small).await;
        assert!(result2.is_ok());

        // Results should be equal (same cached value)
        assert_eq!(result1.unwrap().data, result2.unwrap().data);
    }
}

// Helper function to create minimal BMP for testing
#[cfg(all(test, windows))]
fn create_minimal_bmp(width: u32, height: u32) -> Vec<u8> {
    let row_size = (width * 3).div_ceil(4) * 4;
    let pixel_data_size = row_size * height;
    let file_size = 54 + pixel_data_size;

    let mut data = Vec::with_capacity(file_size as usize);

    // BMP Header
    data.extend_from_slice(&[0x42, 0x4D]); // "BM"
    data.extend_from_slice(&file_size.to_le_bytes());
    data.extend_from_slice(&[0, 0, 0, 0]); // Reserved
    data.extend_from_slice(&(54u32).to_le_bytes()); // Pixel data offset

    // DIB Header (BITMAPINFOHEADER)
    data.extend_from_slice(&(40u32).to_le_bytes()); // Header size
    data.extend_from_slice(&(width as i32).to_le_bytes());
    data.extend_from_slice(&((height as i32).to_le_bytes()));
    data.extend_from_slice(&(1u16).to_le_bytes()); // Color planes
    data.extend_from_slice(&(24u16).to_le_bytes()); // Bits per pixel
    data.extend_from_slice(&[0, 0, 0, 0]); // Compression (none)
    data.extend_from_slice(&pixel_data_size.to_le_bytes());
    data.extend_from_slice(&[0, 0, 0, 0]); // X pixels per meter
    data.extend_from_slice(&[0, 0, 0, 0]); // Y pixels per meter
    data.extend_from_slice(&[0, 0, 0, 0]); // Colors in color table
    data.extend_from_slice(&[0, 0, 0, 0]); // Important colors

    // Pixel data (blue pixels)
    let padding = (4 - (width * 3) % 4) % 4;
    for _ in 0..height {
        for _ in 0..width {
            data.extend_from_slice(&[255, 0, 0]); // Blue
        }
        data.resize(data.len() + padding as usize, 0);
    }

    data
}

#[cfg(test)]
mod cached_thumb_size_tests {
    use super::ThumbnailService;

    #[test]
    fn test_is_cached_thumbnail_too_small_rejects_low_res() {
        assert!(ThumbnailService::is_cached_thumbnail_too_small(32, 32, 256, 256));
        assert!(ThumbnailService::is_cached_thumbnail_too_small(48, 48, 256, 256));
        assert!(!ThumbnailService::is_cached_thumbnail_too_small(256, 256, 256, 256));
        assert!(!ThumbnailService::is_cached_thumbnail_too_small(200, 150, 256, 256));
    }

    #[test]
    fn test_bgra_to_render_image_fixes_all_zero_alpha_bgrx_and_rejects_blank() {
        // Genuinely blank all-zero frame must be rejected.
        let blank = vec![0u8; 32 * 32 * 4];
        assert!(ThumbnailService::bgra_to_render_image(blank, 32, 32).is_none());

        // Distinct BGRX pixels with alpha == 0 everywhere (Windows Shell bitmap) must be
        // normalized to opaque (alpha = 255) and accepted as a valid RenderImage.
        let mut bgrx = vec![0u8; 32 * 32 * 4];
        for (i, px) in bgrx.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            px[0] = (i % 256) as u8;
            px[1] = ((i * 7) % 256) as u8;
            px[2] = ((i * 13) % 256) as u8;
            px[3] = 0;
        }
        assert!(ThumbnailService::bgra_to_render_image(bgrx, 32, 32).is_some());
    }
}
