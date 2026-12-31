//! In-app Mica: a live, blurred copy of the user's wallpaper drawn as the
//! window backdrop under translucent UI layers.
//!
//! Real Mica samples the wallpaper *behind the window* every frame. Regen
//! per move would cost a JPEG decode + blur each tick, so this module
//! splits the work: the wallpaper is blurred ONCE per source/screen change
//! (background `watch_source`, ~2s ticks), and every frame the renderer just
//! *slides* that full-screen blur under the window from the live window
//! bounds (`placement`). Moving/resizing costs zero regen — pure layout —
//! so tracking is instant, and wallpaper changes rebuild the blur.

use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

/// Current backdrop path for the renderer (cheap read, called per frame).
static BACKDROP_PATH: OnceLock<RwLock<Option<PathBuf>>> = OnceLock::new();

/// Full-screen blur + the virtual-screen dims it was baked for. Kept in
/// memory so `placement()` is pure math — the render path must never touch
/// the filesystem (per-frame I/O stalls resize drags and leaves stale
/// frames: missing caption buttons, blank regions, refused edges).
static FULL_BLUR: OnceLock<RwLock<Option<(PathBuf, i32, i32)>>> = OnceLock::new();

fn full_slot() -> &'static RwLock<Option<(PathBuf, i32, i32)>> {
    FULL_BLUR.get_or_init(|| RwLock::new(None))
}

fn set_full(path: PathBuf, vw: i32, vh: i32) {
    set(Some(path.clone()));
    if let Ok(mut g) = full_slot().write() {
        *g = Some((path, vw, vh));
    }
}

fn slot() -> &'static RwLock<Option<PathBuf>> {
    BACKDROP_PATH.get_or_init(|| RwLock::new(None))
}

/// Current backdrop path for the renderer (cheap read, called per frame).
pub fn current() -> Option<PathBuf> {
    slot().read().ok().and_then(|g| g.clone())
}

fn set(p: Option<PathBuf>) {
    if let Ok(mut g) = slot().write() {
        *g = p;
    }
}

/// Main window handle for out-of-band OS repaint requests.
static MAIN_HWND: OnceLock<isize> = OnceLock::new();

/// Remember the main window handle (called once at window creation).
pub fn set_main_hwnd(h: isize) {
    let _ = MAIN_HWND.set(h);
}

/// Whether the main HWND was captured (guard against unset-handle no-ops).
pub fn main_hwnd_set() -> bool {
    MAIN_HWND.get().is_some()
}

#[cfg_attr(not(windows), allow(dead_code))]
fn resolve_hwnd(hwnd: isize) -> Option<isize> {
    if hwnd != 0 {
        Some(hwnd)
    } else {
        MAIN_HWND.get().copied()
    }
}

/// Query the OS directly for whether a specific window handle is maximized
/// (falling back to the main window when `hwnd == 0`).
pub fn is_hwnd_maximized(hwnd: isize) -> Option<bool> {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::IsZoomed;
        let h = resolve_hwnd(hwnd)?;
        Some(unsafe { IsZoomed(HWND(h as *mut core::ffi::c_void)).as_bool() })
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
        None
    }
}

/// Query the OS directly for whether the main window is currently maximized.
/// Keeps caption button state in sync across native Aero Snap / drag-restore.
pub fn is_main_hwnd_maximized() -> Option<bool> {
    is_hwnd_maximized(0)
}

/// Synchronize GPUI's internal `window.viewport_size` with the OS client rect
/// by posting an asynchronous `WM_SIZE` message to a specific window handle
/// (falling back to the main window when `hwnd == 0`).
pub fn sync_window_size_for(hwnd: isize) {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{
            GetClientRect, IsIconic, IsZoomed, PostMessageW, SIZE_MAXIMIZED, SIZE_RESTORED, WM_SIZE,
        };
        if let Some(h) = resolve_hwnd(hwnd) {
            unsafe {
                let win_hwnd = HWND(h as *mut core::ffi::c_void);
                if !IsIconic(win_hwnd).as_bool() {
                    let mut rc = RECT::default();
                    if GetClientRect(win_hwnd, &mut rc).is_ok() {
                        let w = (rc.right - rc.left).max(1) as usize;
                        let h_px = (rc.bottom - rc.top).max(1) as usize;
                        let wparam = if IsZoomed(win_hwnd).as_bool() {
                            SIZE_MAXIMIZED as usize
                        } else {
                            SIZE_RESTORED as usize
                        };
                        let lparam = ((h_px & 0xFFFF) << 16) | (w & 0xFFFF);
                        let _ = PostMessageW(
                            Some(win_hwnd),
                            WM_SIZE,
                            WPARAM(wparam),
                            LPARAM(lparam as isize),
                        );
                    }
                }
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
    }
}

/// Synchronize GPUI's internal `window.viewport_size` with the OS client rect
/// by posting an asynchronous `WM_SIZE` message to the main window.
///
/// In `gpui_windows`, `handle_size_change` updates `logical_size` and resizes
/// the DirectX swapchain before invoking `callbacks.resize` (`window.bounds_changed`).
/// If `WM_SIZE` arrived while `AppCell` was mutably borrowed (for example,
/// during a synchronous `SendMessageW` modal drag loop), `logical_size` and
/// the swapchain updated to the new dimensions while `window.viewport_size`
/// remained stuck at the pre-drag size. Posting `WM_SIZE` once the borrow is
/// released drives `handle_size_msg` -> `on_resize` -> `window.bounds_changed(cx)`.
pub fn sync_window_size() {
    sync_window_size_for(0);
}

/// Force the OS to repaint a specific window handle (falling back to the main window).
pub fn force_repaint_for(hwnd: isize) {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::Graphics::Gdi::{
            RedrawWindow, RDW_ALLCHILDREN, RDW_ERASE, RDW_INVALIDATE,
        };
        if let Some(h) = resolve_hwnd(hwnd) {
            unsafe {
                let _ = RedrawWindow(
                    Some(HWND(h as *mut core::ffi::c_void)),
                    None,
                    None,
                    RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
                );
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
    }
}

/// Force the OS to repaint the window, bypassing GPUI's dirty tracking.
/// Used after geometry settles: if a mid-drag frame is stuck on screen,
/// a real WM_PAINT heals what notify/pump-wake could not.
pub fn force_repaint() {
    force_repaint_for(0);
}

/// Placement of the full-screen blur for one frame (all logical px).
#[derive(Clone, Debug)]
pub struct MicaGeo {
    pub path: PathBuf,
    pub left: f32,
    pub top: f32,
    pub w: f32,
    pub h: f32,
}

fn cache_dir() -> Option<PathBuf> {
    dirs::data_local_dir().map(|d| d.join("files-rs"))
}

fn hash_tag(parts: &[u64]) -> String {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    parts.hash(&mut h);
    format!("{:016x}", h.finish())
}

/// Newest scheme-2 blur: `mica2_{vw}x{vh}_{tag}.jpg` (+ its screen dims).
fn newest_full() -> Option<(PathBuf, i32, i32)> {
    let dir = cache_dir()?;
    let mut best: Option<(PathBuf, i32, i32, std::time::SystemTime)> = None;
    for e in std::fs::read_dir(&dir).ok()?.flatten() {
        let p = e.path();
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !name.starts_with("mica2_") || !name.ends_with(".jpg") {
            continue;
        }
        let Some((vw, vh)) = dims_of(&p) else {
            continue;
        };
        let Ok(meta) = std::fs::metadata(&p) else {
            continue;
        };
        let Ok(mt) = meta.modified() else {
            continue;
        };
        if best.as_ref().map(|b| mt > b.3).unwrap_or(true) {
            best = Some((p, vw, vh, mt));
        }
    }
    best.map(|(p, vw, vh, _)| (p, vw, vh))
}

/// Publish last run's blur instantly (called on window open).
/// Old pre-tracker caches are cleaned up in `ensure_async()` off the startup path.
pub fn prime() {
    if let Some((p, vw, vh)) = newest_full() {
        set_full(p, vw, vh);
    }
}

/// Screen dims baked into a `mica2_{vw}x{vh}_{tag}.jpg` filename.
fn dims_of(p: &Path) -> Option<(i32, i32)> {
    let name = p.file_name()?.to_str()?;
    let dims = name.trim_start_matches("mica2_").trim_end_matches(".jpg");
    let (ws, rest) = dims.split_once('x')?;
    let (hs, _) = rest.split_once('_')?;
    Some((ws.parse().ok()?, hs.parse().ok()?))
}

/// One-shot full blur for instant first paint when no cache exists yet.
pub fn ensure_async() {
    if let Some(dir) = cache_dir() {
        let entries = std::fs::read_dir(&dir).ok().map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .map(|n| {
                            n == "mica_wallpaper.jpg"
                                || (n.starts_with("mica_") && !n.starts_with("mica2_"))
                        })
                        .unwrap_or(false)
                })
                .collect::<Vec<_>>()
        });
        for old in entries.into_iter().flatten() {
            let _ = std::fs::remove_file(old);
        }
    }
    if current().is_some() {
        return;
    }
    let src = match current_wallpaper() {
        Some(s) => s,
        None => return,
    };
    let v = virtual_screen();
    if let Some(p) = render_full_cover(&src, &v)
        && current().is_none() {
            set_full(p, v.w, v.h);
        }
}

/// Per-frame placement: slide the full-screen blur under the live window
/// origin. Pure math over the in-memory cache — zero I/O, so tracking is
/// instant even mid-drag.
pub fn placement(win_x: f32, win_y: f32, scale: f32) -> Option<MicaGeo> {
    placement_for_window(win_x, win_y, 0.0, 0.0, scale)
}

/// Same as `placement`, but guarantees the blur covers at least `(win_w, win_h)`
/// with no uncovered margin on startup or DPI changes.
pub fn placement_for_window(
    win_x: f32,
    win_y: f32,
    win_w: f32,
    win_h: f32,
    scale: f32,
) -> Option<MicaGeo> {
    let s = scale.max(0.5);
    let (path, vw, vh) = full_slot().read().ok().and_then(|g| g.clone())?;
    let v = virtual_screen();
    let w = (vw as f32 / s).max(win_w);
    let h = (vh as f32 / s).max(win_h);
    let left = (v.x as f32 / s - win_x).min(0.0);
    let top = (v.y as f32 / s - win_y).min(0.0);
    Some(MicaGeo {
        path,
        left,
        top,
        w,
        h,
    })
}

// ── wallpaper source + layout ─────────────────────────────────────────────

struct Wallpaper {
    path: PathBuf,
    iw: u32,
    ih: u32,
    style: WallpaperStyle,
    mtime_ns: u64,
    len: u64,
}

#[derive(Clone, Copy)]
#[cfg_attr(not(windows), allow(dead_code))]
enum WallpaperStyle {
    Fill,
    Stretch,
    Fit,
    Center,
    Span,
    Tile,
}

fn current_wallpaper() -> Option<Wallpaper> {
    #[cfg(not(windows))]
    {
        None
    }
    #[cfg(windows)]
    {
        let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
        let desktop = hkcu.open_subkey(r"Control Panel\Desktop").ok()?;
        let raw: String = desktop.get_value("Wallpaper").ok()?;
        let path = PathBuf::from(raw);
        if !path.is_file() {
            return None;
        }
        let (iw, ih) = image::image_dimensions(&path).ok()?;
        if iw == 0 || ih == 0 {
            return None;
        }
        let style_raw: String = desktop.get_value("WallpaperStyle").unwrap_or_default();
        let tile_raw: String = desktop.get_value("TileWallpaper").unwrap_or_default();
        let style = match (style_raw.as_str(), tile_raw.as_str()) {
            ("10", _) => WallpaperStyle::Fill,
            ("2", _) => WallpaperStyle::Stretch,
            ("6", _) => WallpaperStyle::Fit,
            ("22", _) => WallpaperStyle::Span,
            (_, "1") => WallpaperStyle::Tile,
            _ => WallpaperStyle::Center,
        };
        let meta = std::fs::metadata(&path).ok()?;
        let mtime_ns = meta
            .modified()
            .ok()?
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_nanos() as u64;
        Some(Wallpaper {
            path,
            iw,
            ih,
            style,
            mtime_ns,
            len: meta.len(),
        })
    }
}

#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq)]
struct ScreenRect {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

#[cfg(windows)]
fn virtual_screen() -> ScreenRect {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN,
    };
    unsafe {
        ScreenRect {
            x: GetSystemMetrics(SM_XVIRTUALSCREEN),
            y: GetSystemMetrics(SM_YVIRTUALSCREEN),
            w: GetSystemMetrics(SM_CXVIRTUALSCREEN),
            h: GetSystemMetrics(SM_CYVIRTUALSCREEN),
        }
    }
}

#[cfg(not(windows))]
#[derive(Clone, Copy, Debug, PartialEq)]
struct ScreenRect {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

#[cfg(not(windows))]
fn virtual_screen() -> ScreenRect {
    ScreenRect { x: 0, y: 0, w: 0, h: 0 }
}

/// Virtual-screen rect → wallpaper-image scale + origin, mirroring DWM's
/// layout for the configured style. None for Tile (whole-image blur).
fn layout_map(wp: &Wallpaper, v: &ScreenRect) -> Option<(f64, f64, f64, f64)> {
    let (iw, ih) = (wp.iw as f64, wp.ih as f64);
    let (vw, vh) = (v.w as f64, v.h as f64);
    if vw <= 0.0 || vh <= 0.0 {
        return None;
    }
    match wp.style {
        WallpaperStyle::Fill | WallpaperStyle::Span => {
            let s = (vw / iw).max(vh / ih);
            let dw = iw * s;
            let dh = ih * s;
            Some((s, s, v.x as f64 + (vw - dw) / 2.0, v.y as f64 + (vh - dh) / 2.0))
        }
        WallpaperStyle::Stretch => Some((vw / iw, vh / ih, v.x as f64, v.y as f64)),
        WallpaperStyle::Fit => {
            let s = (vw / iw).min(vh / ih);
            let dw = iw * s;
            let dh = ih * s;
            Some((s, s, v.x as f64 + (vw - dw) / 2.0, v.y as f64 + (vh - dh) / 2.0))
        }
        WallpaperStyle::Center => Some((
            1.0,
            1.0,
            v.x as f64 + (vw - iw) / 2.0,
            v.y as f64 + (vh - ih) / 2.0,
        )),
        WallpaperStyle::Tile => None,
    }
}

// ── rendering ─────────────────────────────────────────────────────────────

/// Blur the whole virtual screen once (regen only on source/screen change).
fn render_full_cover(src: &Wallpaper, v: &ScreenRect) -> Option<PathBuf> {
    let full = image::open(&src.path).ok()?;
    let (fw, fh) = (full.width(), full.height());
    // Image region covering the virtual screen (clamped to the image).
    let (mut ix0, mut iy0, mut ix1, mut iy1) = (0i64, 0i64, fw as i64, fh as i64);
    if let Some((sx, sy, ox, oy)) = layout_map(src, v) {
        ix0 = ((v.x as f64 - ox) / sx).round() as i64;
        iy0 = ((v.y as f64 - oy) / sy).round() as i64;
        ix1 = ((v.x as f64 + v.w as f64 - ox) / sx).round() as i64;
        iy1 = ((v.y as f64 + v.h as f64 - oy) / sy).round() as i64;
    }
    ix0 = ix0.clamp(0, fw as i64);
    iy0 = iy0.clamp(0, fh as i64);
    ix1 = ix1.clamp(0, fw as i64);
    iy1 = iy1.clamp(0, fh as i64);
    if ix1 - ix0 < 8 || iy1 - iy0 < 8 {
        return None;
    }
    let crop = full.crop_imm(ix0 as u32, iy0 as u32, (ix1 - ix0) as u32, (iy1 - iy0) as u32);
    // Blur at ~768px wide, stretched to the screen aspect (smooth anyway).
    let tw = 768u32.min(crop.width().max(64));
    let th = ((v.h as f64) * (tw as f64 / v.w.max(1) as f64)).round() as u32;
    let small = image::imageops::resize(
        &crop,
        tw,
        th.max(1),
        image::imageops::FilterType::Triangle,
    );
    let blurred = image::DynamicImage::ImageRgba8(small).blur(12.0);
    let dir = cache_dir()?;
    let _ = std::fs::create_dir_all(&dir);
    let path_hash = {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        src.path.hash(&mut h);
        h.finish()
    };
    let tag = hash_tag(&[
        path_hash,
        src.style as u64,
        src.mtime_ns,
        src.len,
        v.x as u64,
        v.y as u64,
        v.w as u64,
        v.h as u64,
    ]);
    let path = dir.join(format!("mica2_{}x{}_{}.jpg", v.w, v.h, tag));
    if !path.is_file() {
        let tmp_path = dir.join(format!(
            "mica2_{}x{}_{}.{}.tmp",
            v.w,
            v.h,
            tag,
            std::process::id()
        ));
        blurred
            .save_with_format(&tmp_path, image::ImageFormat::Jpeg)
            .ok()?;
        if std::fs::rename(&tmp_path, &path).is_err() {
            let _ = std::fs::remove_file(&tmp_path);
            if !path.is_file() {
                return None;
            }
        }
        prune(&dir);
    }
    Some(path)
}

/// Keep only the 2 newest scheme-2 blurs.
fn prune(dir: &PathBuf) {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .map(|n| n.starts_with("mica"))
                        .unwrap_or(false)
                })
                .collect()
        })
        .unwrap_or_default();
    files.sort_by_key(|p| {
        std::fs::metadata(p)
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
    });
    while files.len() > 2 {
        if let Some(old) = files.first() {
            let _ = std::fs::remove_file(old);
        }
        files.remove(0);
    }
}

// ── watcher ───────────────────────────────────────────────────────────────

/// Background loop: rebuilds the full-screen blur only when the wallpaper
/// source or screen geometry changes (~2s ticks, stat-only when idle).
/// Position tracking needs no work here — the renderer slides the blur
/// per-frame from the live window bounds.
pub fn watch_source() {
    #[cfg(not(windows))]
    {
    }
    #[cfg(windows)]
    {
        let mut last: Option<(PathBuf, u8, u64, u64, i32, i32, i32, i32)> = None;
        loop {
            std::thread::sleep(std::time::Duration::from_millis(2000));
            let v = virtual_screen();
            let src = match current_wallpaper() {
                Some(s) => s,
                None => continue,
            };
            let id = (
                src.path.clone(),
                src.style as u8,
                src.mtime_ns,
                src.len,
                v.x,
                v.y,
                v.w,
                v.h,
            );
            if last.as_ref() != Some(&id) {
                if let Some(p) = render_full_cover(&src, &v) {
                    set_full(p, v.w, v.h);
                    last = Some(id);
                }
            } else if current().is_none()
                && let Some((p, vw, vh)) = newest_full() {
                    set_full(p, vw, vh);
                }
        }
    }
}
