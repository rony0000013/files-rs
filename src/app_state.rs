use crate::config::settings_model::SettingsModel;
use crate::core::path_util::FilesPath;
use crate::domain::git_service::GitService;
use crate::ui::components::dialogs::{DialogType, SettingsTab};
use crate::ui::components::navigation_bar::NavigationBarState;
use crate::ui::components::sidebar_state::{SidebarItemId, SidebarState};
use crate::ui::components::splash_screen::SplashState;
use crate::ui::components::status_bar::StatusBarState;
use crate::ui::views::main_view::{ColumnResizeState, FileItems, MainViewState};
use gpui::*;
use std::collections::HashMap;
use std::num::NonZeroUsize;
use std::sync::{Arc, Mutex};

use crate::core::undo_redo::UndoRedoManager;
use crate::platform::media_player::MfPlayer;
use crate::platform::thumbnail_service::ThumbnailService;
use crate::ui::components::clipboard_manager::ClipboardState;

pub use files_core::path_util::{disk_cache_key, icons_cache_dir};

/// Disk cache filename for a path's extracted thumbnail/icon PNG incorporating
/// file size + mtime so newer/modified files automatically invalidate stale caches.
pub fn thumbnail_disk_cache_key(
    path: &crate::core::path_util::FilesPath,
    size: u64,
    mtime_secs: u64,
) -> String {
    format!("{}_{:x}_{:x}", disk_cache_key(path), size, mtime_secs)
}

/// Count and total size (in bytes) of cached PNG files in `icons_cache_dir()`.
pub fn cached_icon_disk_stats() -> (usize, u64) {
    let dir = icons_cache_dir();
    let mut count = 0usize;
    let mut total_bytes = 0u64;
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for entry in rd.flatten() {
            if let Ok(meta) = entry.metadata()
                && meta.is_file() {
                    count += 1;
                    total_bytes = total_bytes.saturating_add(meta.len());
                }
        }
    }
    (count, total_bytes)
}

/// Lazily populated in-memory index of `.png` filenames present in `icons_cache_dir()`,
/// avoiding per-item `Path::exists()` NTFS syscalls during directory loads and scrolling.
fn disk_thumb_index() -> &'static parking_lot::RwLock<rustc_hash::FxHashSet<String>> {
    static INDEX: std::sync::OnceLock<parking_lot::RwLock<rustc_hash::FxHashSet<String>>> =
        std::sync::OnceLock::new();
    INDEX.get_or_init(|| {
        let mut set = rustc_hash::FxHashSet::default();
        let dir = icons_cache_dir();
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for entry in rd.flatten() {
                let name = entry.file_name();
                if let Some(s) = name.to_str()
                    && s.ends_with(".png")
                {
                    set.insert(s.to_string());
                }
            }
        }
        parking_lot::RwLock::new(set)
    })
}

/// Fast O(1) in-memory check whether `filename` (e.g. `"abc_12_34.png"`) exists in the disk cache.
pub fn disk_thumb_exists_fast(filename: &str) -> bool {
    disk_thumb_index().read().contains(filename)
}

/// Register a newly written PNG path in the in-memory disk cache index.
pub fn register_disk_thumb_cached(path: &std::path::Path) {
    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        disk_thumb_index().write().insert(name.to_string());
    }
}

/// Clear the in-memory disk cache index (call when the user clears thumbnail cache).
pub fn clear_disk_thumb_index() {
    disk_thumb_index().write().clear();
}

/// In-memory cache mapping extension keys (`"rs"`, `"txt"`, `"_noext"`, `"__folder"`)
/// to their resolved `_ext_<key>.png` paths so non-thumbnail items resolve with zero I/O.
fn ext_icon_cache() -> &'static parking_lot::RwLock<rustc_hash::FxHashMap<String, std::path::PathBuf>> {
    static CACHE: std::sync::OnceLock<
        parking_lot::RwLock<rustc_hash::FxHashMap<String, std::path::PathBuf>>,
    > = std::sync::OnceLock::new();
    CACHE.get_or_init(|| parking_lot::RwLock::new(rustc_hash::FxHashMap::default()))
}

pub fn get_ext_icon_cached(ext_key: &str) -> Option<std::path::PathBuf> {
    ext_icon_cache().read().get(ext_key).cloned()
}

pub fn put_ext_icon_cached(ext_key: String, png_path: std::path::PathBuf) {
    ext_icon_cache().write().insert(ext_key, png_path);
}

pub fn clear_ext_icon_cache() {
    ext_icon_cache().write().clear();
}

/// Prune oldest cached PNG files on disk when exceeding `max_files`.
pub fn prune_disk_thumbnail_cache(max_files: usize) {
    let dir = icons_cache_dir();
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return;
    };
    let mut entries: Vec<(std::path::PathBuf, std::time::SystemTime)> = Vec::new();
    for entry in rd.flatten() {
        let p = entry.path();
        if p.extension().and_then(|e| e.to_str()) != Some("png") {
            continue;
        }
        if let Ok(meta) = entry.metadata()
            && meta.is_file() {
                let mtime = meta
                    .modified()
                    .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                entries.push((p, mtime));
            }
    }
    if entries.len() <= max_files {
        return;
    }
    entries.sort_unstable_by_key(|(_, t)| *t);
    let remove_count = entries.len().saturating_sub(max_files);
    let mut index = disk_thumb_index().write();
    for (p, _) in entries.into_iter().take(remove_count) {
        if std::fs::remove_file(&p).is_ok()
            && let Some(name) = p.file_name().and_then(|n| n.to_str())
        {
            index.remove(name);
        }
    }
}

/// Default maximum icon temp-path entries retained in RAM (LRU-evicted beyond this).
/// Scales up/down dynamically with `config.experimental.thumbnail_cache_size_limit`.
pub const MAX_ICON_CACHE_ENTRIES: usize = 8_192;

/// Maximum in-memory `RenderImage` icons retained for instant race-free rendering
/// before async PNG writes finish landing on disk.
pub const MAX_RENDER_ICON_CACHE_ENTRIES: usize = 512;

/// Maximum number of directories retained in the stale-while-revalidate snapshot LRU.
pub const MAX_DIR_SNAPSHOT_CACHE_ENTRIES: usize = 64;

/// Maximum item count per cached directory snapshot so huge 50k+ directories don't duplicate RAM.
pub const MAX_SNAPSHOT_ITEMS: usize = 25_000;

/// Maximum item count per pinned open-tab snapshot so switching back to an open tab is instant.
pub const MAX_OPEN_TAB_SNAPSHOT_ITEMS: usize = 50_000;

/// Normalize a path for directory snapshot cache lookup (strips trailing separators
/// while preserving drive roots, and ASCII-lowercases on Windows).
pub fn snapshot_cache_key(path: &FilesPath) -> FilesPath {
    let mut s = path.to_string_lossy().into_owned();
    while (s.ends_with('\\') || s.ends_with('/')) && s.len() > 1 {
        if cfg!(windows) && s.len() == 3 && s.as_bytes()[1] == b':' {
            break;
        }
        s.pop();
    }
    #[cfg(windows)]
    {
        s.make_ascii_lowercase();
    }
    FilesPath::new(s)
}

/// Parent-directory index for `icon_cache` so `sync_pane_icon_paths` runs in O(dir items)
/// instead of scanning every entry in the LRU cache.
pub type IconDirIndex =
    rustc_hash::FxHashMap<std::path::PathBuf, rustc_hash::FxHashSet<FilesPath>>;

/// Insert `(path, png)` into `icon_cache` while keeping `dir_index` in sync (including LRU eviction).
pub fn put_icon_cache_entry(
    cache: &mut lru::LruCache<FilesPath, std::path::PathBuf>,
    dir_index: &mut IconDirIndex,
    path: FilesPath,
    png: std::path::PathBuf,
) {
    if let Some((evicted_path, _)) = cache.push(path.clone(), png)
        && evicted_path != path
        && let Some(parent) = evicted_path.as_path().parent()
        && let Some(set) = dir_index.get_mut(parent)
    {
        set.remove(&evicted_path);
        if set.is_empty() {
            dir_index.remove(parent);
        }
    }
    if let Some(parent) = path.as_path().parent() {
        dir_index
            .entry(parent.to_path_buf())
            .or_default()
            .insert(path);
    }
}

/// Remove `path` from both `icon_cache` and `dir_index`.
pub fn pop_icon_cache_entry(
    cache: &mut lru::LruCache<FilesPath, std::path::PathBuf>,
    dir_index: &mut IconDirIndex,
    path: &FilesPath,
) -> Option<std::path::PathBuf> {
    let removed = cache.pop(path);
    if let Some(parent) = path.as_path().parent()
        && let Some(set) = dir_index.get_mut(parent)
    {
        set.remove(path);
        if set.is_empty() {
            dir_index.remove(parent);
        }
    }
    removed
}

/// Clear both `icon_cache` and `dir_index` (plus in-memory extension/disk indexes).
pub fn clear_icon_cache(
    cache: &mut lru::LruCache<FilesPath, std::path::PathBuf>,
    dir_index: &mut IconDirIndex,
) {
    cache.clear();
    dir_index.clear();
    clear_ext_icon_cache();
    clear_disk_thumb_index();
}

/// Collect cached icon paths belonging to `dir` using the parent-directory index in O(dir items).
pub fn icon_paths_for_dir_indexed(
    cache: &lru::LruCache<FilesPath, std::path::PathBuf>,
    dir_index: &IconDirIndex,
    dir: &std::path::Path,
) -> HashMap<FilesPath, std::path::PathBuf> {
    let Some(paths) = dir_index.get(dir) else {
        return HashMap::new();
    };
    let mut map = HashMap::with_capacity(paths.len());
    for p in paths {
        if let Some(png) = cache.peek(p) {
            map.insert(p.clone(), png.clone());
        }
    }
    map
}

/// Cached directory listing snapshot used for instant stale-while-revalidate tab switching
/// (especially critical when a tab's folder resides on a spun-down HDD).
#[derive(Clone)]
pub struct CachedDirSnapshot {
    pub items: Vec<crate::domain::metadata::FileItem>,
    pub folder_background: crate::ui::views::main_view::FolderBackground,
    pub git_branch: Option<String>,
}

/// Cross-platform trackpad gesture accumulator (pinch-to-zoom & two-finger horizontal swipe).
#[derive(Debug, Default)]
pub struct TrackpadGestureState {
    pub pinch_active: bool,
    pub swipe_accum_x: f32,
    pub swipe_accum_y: f32,
    pub swipe_triggered: bool,
    pub last_swipe_nav: Option<std::time::Instant>,
}

impl TrackpadGestureState {
    /// Compute the next zoom level from a pinch event delta (clamped to `0.0..=1.0`).
    #[inline]
    pub fn compute_pinch_zoom(current_zoom: f32, delta: f32) -> f32 {
        (current_zoom + delta * 0.65).clamp(0.0, 1.0)
    }

    /// Feed a pixel-delta scroll event to detect a two-finger horizontal swipe gesture.
    /// Returns `Some(true)` for Navigate Back (swipe right, `accum_x > 0`),
    /// `Some(false)` for Navigate Forward (swipe left, `accum_x < 0`), or `None`.
    pub fn feed_horizontal_swipe(
        &mut self,
        dx: f32,
        dy: f32,
        phase: gpui::TouchPhase,
        now: std::time::Instant,
    ) -> Option<bool> {
        match phase {
            gpui::TouchPhase::Started => {
                self.swipe_accum_x = 0.0;
                self.swipe_accum_y = 0.0;
                self.swipe_triggered = false;
                None
            }
            gpui::TouchPhase::Moved => {
                self.swipe_accum_x += dx;
                self.swipe_accum_y += dy;
                let cooldown_ok = self
                    .last_swipe_nav
                    .is_none_or(|t| now.duration_since(t) >= std::time::Duration::from_millis(450));
                if !self.swipe_triggered
                    && cooldown_ok
                    && self.swipe_accum_x.abs() >= 90.0
                    && self.swipe_accum_x.abs() > self.swipe_accum_y.abs() * 1.5
                {
                    self.swipe_triggered = true;
                    self.last_swipe_nav = Some(now);
                    return Some(self.swipe_accum_x > 0.0);
                }
                None
            }
            gpui::TouchPhase::Ended | gpui::TouchPhase::Cancelled => {
                self.swipe_accum_x = 0.0;
                self.swipe_accum_y = 0.0;
                self.swipe_triggered = false;
                None
            }
        }
    }
}

/// Collects only the cached icon paths belonging to `dir` (children whose
/// parent is `dir`), so `MainViewState::icon_paths` stays proportional to the
/// visible directory instead of the whole session history.
pub fn icon_paths_for_dir(
    cache: &lru::LruCache<FilesPath, std::path::PathBuf>,
    dir: &std::path::Path,
) -> HashMap<FilesPath, std::path::PathBuf> {
    cache
        .iter()
        .filter(|(p, _)| p.as_path().parent() == Some(dir))
        .map(|(p, v)| (p.clone(), v.clone()))
        .collect()
}

/// State of a tag across selected items
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagState {
    /// All selected items have this tag
    All,
    /// Some selected items have this tag
    Some,
    /// No selected items have this tag
    None,
}

pub struct AppState {
    /// Unique identifier for this window in `WindowTabRegistry`
    pub window_id: u64,
    /// Native Win32 HWND for this window (0 on non-Windows or before init)
    pub window_hwnd: isize,
    pub settings: Entity<SettingsModel>,
    pub localization: Entity<crate::localization::localization::LocalizationManager>,
    pub navigation: Entity<crate::core::navigation_manager::NavigationState>,
    pub main_view: MainViewState,
    pub file_items: Entity<FileItems>,
    /// Independent state for the secondary pane in Dual-Pane split view
    pub secondary_view: MainViewState,
    /// Independent `FileItems` entity for the secondary pane's `uniform_list` closures
    pub secondary_file_items: Entity<FileItems>,
    pub nav_bar: NavigationBarState,
    pub sidebar: SidebarState,
    pub sidebar_visible: bool,
    pub status_bar: StatusBarState,
    pub status_center: crate::ui::components::status_center::StatusCenterState,
    pub compact_overlay: crate::ui::components::compact_overlay::CompactOverlayState,
    pub progress_engine: Arc<crate::core::progress::ProgressEngine>,
    pub db: Arc<crate::core::database::Database>,
    pub tag_service: Arc<crate::core::tag_service::TagService>,
    pub git_service: Arc<GitService>,
    /// Cached `(loading, loaded_at, tag_counts)` so Settings/Home render never runs SQLite per frame.
    pub cached_tag_counts: Arc<Mutex<(bool, Option<std::time::Instant>, HashMap<String, i64>)>>,
    pub clipboard: ClipboardState,
    pub active_dialog: Option<DialogType>,
    /// Filee-style cursor-centered Radial "Donut" Dial overlay state.
    pub radial_dial: Option<crate::ui::components::radial_dial::RadialDialState>,
    pub active_settings_tab: SettingsTab,
    pub settings_ui: crate::ui::components::dialogs::SettingsUiState,
    pub is_fullscreen: bool,
    pub action_registry: crate::core::action_registry::ActionRegistry,
    pub show_shortcut_overlay: bool,
    pub session_service: crate::core::session_service::SessionService,
    pub splash_state: SplashState,
    pub thumbnail_service: Arc<ThumbnailService>,
    /// Active native video playback session (Media Foundation pump).
    /// `None` = timeline simulation (audio files, ffmpeg-backend fallback).
    pub video_player: Option<MfPlayer>,
    /// Cache of extracted icon temp file paths, keyed by FilesPath.
    /// LRU-bounded (configured via `thumbnail_cache_size_limit`) so session-long
    /// browsing remembers many thumbnails without unbounded RAM growth.
    pub icon_cache: Arc<Mutex<lru::LruCache<FilesPath, std::path::PathBuf>>>,
    /// Bounded LRU cache of decoded in-memory `RenderImage` icons for instant race-free paint.
    pub render_icon_cache: Arc<Mutex<lru::LruCache<FilesPath, std::sync::Arc<gpui::RenderImage>>>>,
    /// Parent-directory index companion to `icon_cache` for O(dir items) lookup.
    pub icon_dir_index: Arc<parking_lot::Mutex<IconDirIndex>>,
    /// In-flight thumbnail extractions currently queued or running (prevents duplicate work).
    pub in_flight_thumbnails: Arc<Mutex<std::collections::HashSet<FilesPath>>>,
    /// Monotonic generation bumped when the visible viewport changes, allowing stale
    /// high-priority thumbnail jobs to bail immediately without wasting COM/WIC work.
    pub viewport_thumb_gen: Arc<std::sync::atomic::AtomicU64>,
    /// Bounded GPU image cache entity for file-view thumbnails
    pub image_cache: Option<Entity<crate::ui::components::bounded_image_cache::BoundedImageCache>>,
    /// Cache of tab folder thumbnail paths, keyed by FilesPath
    pub tab_thumbnail_cache: Arc<Mutex<HashMap<FilesPath, std::path::PathBuf>>>,
    /// Pinned directory snapshots for currently open tabs (never evicted by LRU browsing).
    pub open_tab_snapshots: rustc_hash::FxHashMap<FilesPath, CachedDirSnapshot>,
    /// Bounded LRU cache of directory listings for instant stale-while-revalidate tab switching
    pub dir_snapshot_cache: lru::LruCache<FilesPath, CachedDirSnapshot>,
    /// Cross-platform trackpad gesture state (pinch-to-zoom, horizontal swipe back/forward)
    pub trackpad_gesture: TrackpadGestureState,
    /// Undo/redo manager for file operations
    pub undo_redo: UndoRedoManager,
    /// Tab drag, scroll animation, hover preview, and cross-window docking state
    pub tab_drag: TabDragState,
    /// Focus handle for the main content area (for keyboard events)
    pub main_focus: Option<gpui::FocusHandle>,
    /// Persistent focus handle for the breadcrumb sibling dropdown
    pub breadcrumb_focus: Option<gpui::FocusHandle>,
    /// Persistent state for the WizTree-style Disk Usage Analyzer tab.
    pub disk_usage: Option<crate::ui::components::dialogs::disk_usage_dialog::DiskUsageDialogState>,
    /// Deferred request to focus `main_focus` on the next render frame (e.g. starting rename from menu)
    pub pending_focus_main: bool,
    /// Deferred request to toggle OS window fullscreen on next render frame
    pub pending_toggle_fullscreen: bool,
    /// Whether the window is currently maximized
    pub is_maximized: bool,
    /// Ultra-fast thumbnail cache with hash-based invalidation
    pub thumbnail_cache: crate::domain::thumbnail_cache::ThumbnailCache,
    /// Cooperative cancellation guard for in-flight directory navigation tasks (primary pane)
    pub nav_cancel_guard: crate::core::perf::cancellable_load::CancelGuard,
    /// Cooperative cancellation guard for in-flight directory navigation tasks (secondary pane)
    pub nav_cancel_guard_secondary: crate::core::perf::cancellable_load::CancelGuard,
    /// Last known live window size (for responsive tab bar metrics and page navigation)
    pub last_window_size: gpui::Size<gpui::Pixels>,
    /// Last known window origin in screen coordinates
    pub last_window_origin: gpui::Point<gpui::Pixels>,
    /// Last known display scale factor
    pub last_scale_factor: f32,
    /// Buffer for incremental type-to-select file jumping
    pub type_to_select_buffer: String,
    /// Timestamp of the last type-to-select keystroke
    pub type_to_select_last_time: Option<std::time::Instant>,
    /// Active floating right-click context menu for any text field
    pub text_context_menu: Option<crate::ui::components::text_input::TextInputContextMenuState>,
    /// Whether Alt-keytip badges are currently visible
    pub keytips_visible: bool,
    /// Temporarily highlighted button `(button_id, started_at)` after keytip activation
    pub highlighted_button: Option<(String, std::time::Instant)>,
    /// Fluent entrance animation progress (0.0..=1.0) for dialogs, context menus, and toolbar flyouts
    pub overlay_entrance_progress: f32,
    /// Monotonic counter incremented each time a ContextMenu opens (re-triggers entrance animation)
    pub context_menu_gen: u64,
    /// Pending first key of a multi-key chord (e.g., `g` waiting for `h`/`d`/`c`/`p`/`g`).
    pub pending_chord: Option<(String, std::time::Instant)>,
    /// Persistent `portable-pty` session backing the F4 terminal drawer.
    pub pty_session: Option<crate::core::pty_terminal::PtyTerminalSession>,
    /// Fluent entrance animation progress (0.0..=1.0) for context-menu flyout submenus
    pub submenu_entrance_progress: f32,
    /// State for the separate OS Properties window (when `open_properties_in_separate_window` is enabled)
    pub standalone_properties:
        Option<Box<crate::ui::dialog_services::custom_properties_dialog::CustomPropertiesState>>,
    /// Active File Picker / System Dialog Mode state (`Some` when launched with `--picker`)
    pub picker: Option<crate::ui::components::file_picker::PickerState>,
    /// Shared output slot written when the user confirms a Picker dialog (`None` = cancelled)
    pub picker_result_out: Option<Arc<Mutex<Option<Vec<std::path::PathBuf>>>>>,
    /// Persistent system tray manager kept alive while tray icon is enabled
    pub tray_manager: Arc<parking_lot::Mutex<crate::core::tray_service::SystemTrayManager>>,
    /// Reply sender for the currently visible interactive transfer conflict dialog
    pub pending_conflict_reply:
        Option<tokio::sync::oneshot::Sender<(files_core::conflict_resolution::Resolution, bool)>>,
    /// Queued conflict prompts waiting for the current conflict dialog to be resolved
    pub queued_conflicts:
        std::collections::VecDeque<crate::core::transfer::ConflictPromptRequest>,
    /// Child folder name to select and scroll into view after navigating up
    pub pending_select_child_name: Option<String>,
    /// Embedded F4 tracking terminal/command drawer visibility
    pub terminal_drawer_open: bool,
    /// Whether the F4 terminal drawer command input currently has keyboard focus
    pub terminal_drawer_focused: bool,
    /// Text input state for the F4 terminal drawer command line
    pub terminal_input: crate::ui::components::text_input::TextInputState,
    /// Executed command history for the F4 terminal drawer: `(cmd, output, is_err)`
    pub terminal_history: Vec<(String, String, bool)>,
    /// Floating hover preview card state: `(path, name, size, mouse_pos)`
    pub hover_preview_item:
        Option<(std::path::PathBuf, String, u64, gpui::Point<gpui::Pixels>)>,
}

impl AppState {
    pub fn new(
        root: FilesPath,
        file_items: Entity<FileItems>,
        settings: Entity<SettingsModel>,
        localization: Entity<crate::localization::localization::LocalizationManager>,
        navigation: Entity<crate::core::navigation_manager::NavigationState>,
        progress_engine: Arc<crate::core::progress::ProgressEngine>,
        db: Arc<crate::core::database::Database>,
        cx: &gpui::App,
    ) -> Self {
        let config = settings.read(cx);
        let thumb_limit = (config.config().experimental.thumbnail_cache_size_limit as usize)
            .clamp(512, 4_096);
        let default_view_mode = config.config().view.default_view_mode;
        let sort_prio = config.config().view.sort_priority.as_str();
        let folders_first = sort_prio == "folders_first";
        let files_first = sort_prio == "files_first";
        let mut main_view = MainViewState::new(root.clone(), default_view_mode);
        main_view.sort.folders_first = folders_first;
        main_view.sort.files_first = files_first;
        if !config.config().appearance.toolbar_button_order.is_empty() {
            main_view.toolbar_customization.button_order =
                config.config().appearance.toolbar_button_order.clone();
        }
        for hidden_id in &config.config().appearance.toolbar_hidden_buttons {
            main_view
                .toolbar_customization
                .visible_buttons
                .insert(hidden_id.clone(), false);
        }
        let mut secondary_view = MainViewState::new(root.clone(), default_view_mode);
        secondary_view.sort.folders_first = folders_first;
        secondary_view.sort.files_first = files_first;

        Self {
            window_id: crate::ui::components::tab_interactions::next_window_id(),
            window_hwnd: 0,
            settings,
            localization,
            navigation,
            main_view,
            file_items: file_items.clone(),
            secondary_view,
            secondary_file_items: file_items,
            nav_bar: NavigationBarState::new(root),
            sidebar: SidebarState::new_fast(config.config()),
            sidebar_visible: config.config().sidebar.sidebar_visible,
            status_bar: StatusBarState::new(),
            status_center: crate::ui::components::status_center::StatusCenterState::new(),
            compact_overlay: crate::ui::components::compact_overlay::CompactOverlayState::new(),
            progress_engine,
            tag_service: Arc::new(crate::core::tag_service::TagService::new(db.clone())),
            db,
            git_service: Arc::new(GitService),
            cached_tag_counts: Arc::new(Mutex::new((false, None, HashMap::new()))),
            clipboard: ClipboardState::default(),
            active_dialog: None,
            radial_dial: None,
            active_settings_tab: SettingsTab::General,
            settings_ui: crate::ui::components::dialogs::SettingsUiState::default(),
            is_fullscreen: false,
            action_registry: config
                .config()
                .action_bindings
                .clone()
                .unwrap_or_default(),
            show_shortcut_overlay: false,
            splash_state: SplashState::new(),
            session_service: {
                let session_path =
                    crate::core::session_service::SessionService::default_session_path();
                crate::core::session_service::SessionService::new(session_path)
            },
            thumbnail_service: Arc::new(ThumbnailService::new()),
            video_player: None,
            icon_cache: Arc::new(Mutex::new(lru::LruCache::new(
                NonZeroUsize::new(thumb_limit).unwrap(),
            ))),
            render_icon_cache: Arc::new(Mutex::new(lru::LruCache::new(
                NonZeroUsize::new(MAX_RENDER_ICON_CACHE_ENTRIES).unwrap(),
            ))),
            icon_dir_index: Arc::new(parking_lot::Mutex::new(IconDirIndex::default())),
            in_flight_thumbnails: Arc::new(Mutex::new(std::collections::HashSet::new())),
            viewport_thumb_gen: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            tab_thumbnail_cache: Arc::new(Mutex::new(HashMap::new())),
            open_tab_snapshots: rustc_hash::FxHashMap::default(),
            dir_snapshot_cache: lru::LruCache::new(
                NonZeroUsize::new(MAX_DIR_SNAPSHOT_CACHE_ENTRIES).unwrap(),
            ),
            trackpad_gesture: TrackpadGestureState::default(),
            image_cache: None,
            undo_redo: UndoRedoManager::new(),
            tab_drag: TabDragState::default(),
            main_focus: None,
            breadcrumb_focus: None,
            disk_usage: None,
            pending_focus_main: false,
            pending_toggle_fullscreen: false,
            is_maximized: false,
            thumbnail_cache: crate::domain::thumbnail_cache::ThumbnailCache::with_capacity(
                thumb_limit,
            ),
            nav_cancel_guard: crate::core::perf::cancellable_load::CancelGuard::new(),
            nav_cancel_guard_secondary: crate::core::perf::cancellable_load::CancelGuard::new(),
            last_window_size: gpui::size(gpui::px(1280.0), gpui::px(800.0)),
            last_window_origin: gpui::point(gpui::px(0.0), gpui::px(0.0)),
            last_scale_factor: 1.0,
            type_to_select_buffer: String::new(),
            type_to_select_last_time: None,
            text_context_menu: None,
            keytips_visible: false,
            highlighted_button: None,
            overlay_entrance_progress: 1.0,
            context_menu_gen: 0,
            pending_chord: None,
            pty_session: None,
            submenu_entrance_progress: 1.0,
            standalone_properties: None,
            picker: None,
            picker_result_out: None,
            tray_manager: Arc::new(parking_lot::Mutex::new(
                crate::core::tray_service::SystemTrayManager::new(),
            )),
            pending_conflict_reply: None,
            queued_conflicts: std::collections::VecDeque::new(),
            pending_select_child_name: None,
            terminal_drawer_open: false,
            terminal_drawer_focused: false,
            terminal_input: crate::ui::components::text_input::TextInputState::new(""),
            terminal_history: Vec::new(),
            hover_preview_item: None,
        }
    }

    /// Look up a cached directory snapshot, checking pinned open-tab snapshots first.
    pub fn get_dir_snapshot(&mut self, path: &FilesPath) -> Option<CachedDirSnapshot> {
        let key = snapshot_cache_key(path);
        if let Some(snap) = self.open_tab_snapshots.get(&key) {
            return Some(snap.clone());
        }
        self.dir_snapshot_cache.get(&key).cloned()
    }

    /// Store a directory snapshot in the LRU cache and, if `is_open_tab`, pin it in `open_tab_snapshots`.
    pub fn put_dir_snapshot(
        &mut self,
        path: &FilesPath,
        snap: CachedDirSnapshot,
        is_open_tab: bool,
    ) {
        let key = snapshot_cache_key(path);
        let len = snap.items.len();
        if is_open_tab && len <= MAX_OPEN_TAB_SNAPSHOT_ITEMS {
            if len <= MAX_SNAPSHOT_ITEMS {
                self.dir_snapshot_cache.put(key.clone(), snap.clone());
            }
            self.open_tab_snapshots.insert(key, snap);
        } else if len <= MAX_SNAPSHOT_ITEMS {
            self.dir_snapshot_cache.put(key, snap);
        }
    }

    /// Remove a directory snapshot from both the LRU cache and pinned open-tab snapshots.
    pub fn remove_dir_snapshot(&mut self, path: &FilesPath) {
        let key = snapshot_cache_key(path);
        self.open_tab_snapshots.remove(&key);
        self.dir_snapshot_cache.pop(&key);
    }

    /// Retain only pinned snapshots belonging to currently open tabs' primary or secondary paths.
    pub fn prune_open_tab_snapshots(&mut self, open_paths: &[FilesPath]) {
        let keep: rustc_hash::FxHashSet<FilesPath> =
            open_paths.iter().map(snapshot_cache_key).collect();
        self.open_tab_snapshots.retain(|k, _| keep.contains(k));
    }

    /// Update only the `git_branch` field on any existing snapshot for `path`.
    pub fn update_dir_snapshot_git_branch(&mut self, path: &FilesPath, branch: Option<String>) {
        let key = snapshot_cache_key(path);
        if let Some(snap) = self.open_tab_snapshots.get_mut(&key) {
            snap.git_branch = branch.clone();
        }
        if let Some(snap) = self.dir_snapshot_cache.peek_mut(&key) {
            snap.git_branch = branch;
        }
    }

    #[inline]
    pub fn active_pane_focus(&self) -> crate::core::navigation_manager::PaneFocus {
        if matches!(
            self.main_view.pane_type,
            crate::ui::views::main_view::PaneType::Dual
        ) {
            self.main_view.active_pane
        } else {
            crate::core::navigation_manager::PaneFocus::Primary
        }
    }

    #[inline]
    pub fn pane_view(&self, focus: crate::core::navigation_manager::PaneFocus) -> &MainViewState {
        match focus {
            crate::core::navigation_manager::PaneFocus::Primary => &self.main_view,
            crate::core::navigation_manager::PaneFocus::Secondary => &self.secondary_view,
        }
    }

    #[inline]
    pub fn pane_view_mut(
        &mut self,
        focus: crate::core::navigation_manager::PaneFocus,
    ) -> &mut MainViewState {
        match focus {
            crate::core::navigation_manager::PaneFocus::Primary => &mut self.main_view,
            crate::core::navigation_manager::PaneFocus::Secondary => &mut self.secondary_view,
        }
    }

    #[inline]
    pub fn active_view(&self) -> &MainViewState {
        self.pane_view(self.active_pane_focus())
    }

    #[inline]
    pub fn active_view_mut(&mut self) -> &mut MainViewState {
        self.pane_view_mut(self.active_pane_focus())
    }

    #[inline]
    pub fn pane_file_items(
        &self,
        focus: crate::core::navigation_manager::PaneFocus,
    ) -> Entity<FileItems> {
        match focus {
            crate::core::navigation_manager::PaneFocus::Primary => self.file_items.clone(),
            crate::core::navigation_manager::PaneFocus::Secondary => {
                self.secondary_file_items.clone()
            }
        }
    }

    #[inline]
    pub fn active_file_items(&self) -> Entity<FileItems> {
        self.pane_file_items(self.active_pane_focus())
    }

    /// Returns `true` if `id` matches the active button highlight within the 320 ms window.
    pub fn is_button_highlighted(&self, id: &str) -> bool {
        highlight_is_active(
            self.highlighted_button.as_ref(),
            id,
            std::time::Instant::now(),
        )
    }

    /// Starts or refreshes the 320 ms activation highlight for `id`.
    pub fn trigger_button_highlight(&mut self, id: impl Into<String>) {
        highlight_trigger(&mut self.highlighted_button, id, std::time::Instant::now());
    }

    /// Clears `highlighted_button` if at least 320 ms have elapsed; returns `true` if cleared.
    pub fn expire_button_highlight(&mut self) -> bool {
        highlight_expire(&mut self.highlighted_button, std::time::Instant::now())
    }

    /// Target main-view content width (excluding target sidebar & side-pane widths).
    /// Using target widths rather than animated widths ensures Grid/Cards/List perform a
    /// single-shot FLIP reflow directly to the final column count when toggling panes.
    pub fn pane_layout_content_width(&self, vp_w: f32) -> f32 {
        let has_side_pane = self.main_view.side_pane
            != crate::ui::views::main_view::SidePaneMode::None
            && !matches!(
                self.main_view.target,
                crate::ui::views::types::ViewTarget::Settings
                    | crate::ui::views::types::ViewTarget::DiskUsage(_)
            );
        compute_pane_layout_content_width(
            vp_w,
            self.sidebar_visible,
            self.sidebar.width,
            has_side_pane,
            self.main_view.side_pane_width.unwrap_or(300.0),
        )
    }
}

/// Pure helper for `AppState::pane_layout_content_width` using target pane widths.
#[inline]
pub fn compute_pane_layout_content_width(
    vp_w: f32,
    sidebar_visible: bool,
    sidebar_target_w: f32,
    has_side_pane: bool,
    side_pane_target_w: f32,
) -> f32 {
    let target_sidebar_w = if sidebar_visible {
        sidebar_target_w
    } else {
        0.0
    };
    let target_sp_w = if has_side_pane {
        side_pane_target_w + 6.0
    } else {
        0.0
    };
    (vp_w.max(400.0) - target_sidebar_w - target_sp_w).max(200.0)
}

const BUTTON_HIGHLIGHT_DURATION: std::time::Duration = std::time::Duration::from_millis(320);

fn highlight_is_active(
    highlighted: Option<&(String, std::time::Instant)>,
    id: &str,
    now: std::time::Instant,
) -> bool {
    matches!(
        highlighted,
        Some((btn_id, since))
            if btn_id == id && now.saturating_duration_since(*since) < BUTTON_HIGHLIGHT_DURATION
    )
}

fn highlight_trigger(
    highlighted: &mut Option<(String, std::time::Instant)>,
    id: impl Into<String>,
    now: std::time::Instant,
) {
    *highlighted = Some((id.into(), now));
}

fn highlight_expire(
    highlighted: &mut Option<(String, std::time::Instant)>,
    now: std::time::Instant,
) -> bool {
    if matches!(
        highlighted.as_ref(),
        Some((_, since)) if now.saturating_duration_since(*since) >= BUTTON_HIGHLIGHT_DURATION
    ) {
        *highlighted = None;
        return true;
    }
    false
}

pub struct SidebarDragState {
    pub dragged_index: usize,
    pub dragged_item_id: SidebarItemId,
    pub current_y: f32,
    pub drop_target_index: Option<usize>,
}

/// Sidebar pinned item drag state for reordering
#[derive(Debug, Clone)]
pub struct SidebarPinnedDragState {
    pub source_index: usize,
    pub current_y: f32,
    pub drop_target_index: Option<usize>,
    pub is_dragging: bool,
}

/// Data for the hover file-preview tooltip shown on short hover delay
#[derive(Debug, Clone)]
pub struct HoverTooltipData {
    /// Screen position of the tooltip
    pub position: gpui::Point<gpui::Pixels>,
    pub item: crate::domain::metadata::FileItem,
}

/// Data for button/command tooltips shown on hover (with keyboard shortcut)
#[derive(Debug, Clone)]
pub struct ButtonTooltipData {
    pub text: String,
    pub shortcut: Option<String>,
    pub position: gpui::Point<gpui::Pixels>,
}

/// Data for rich sidebar tooltips shown on hover (drives, folders, pins)
#[derive(Debug, Clone)]
pub struct SidebarTooltipData {
    pub title: String,
    pub subtitle: Option<String>,
    pub usage_percent: Option<f32>,
    pub detail_line: Option<String>,
    pub position: gpui::Point<gpui::Pixels>,
}

/// Tab drag, smooth scroll physics, hover preview, and cross-window docking state.
#[derive(Clone)]
pub struct TabDragState {
    /// Index of the tab currently being dragged
    pub dragged_index: Option<usize>,
    /// Initial index of the dragged tab when the drag began (for Escape cancel restore)
    pub initial_index: Option<usize>,
    /// Horizontal offset from the tab's left edge where the user grabbed it
    pub grab_offset_x: f32,
    /// Current mouse position during drag (in window-local logical pixels)
    pub current_x: f32,
    pub current_y: f32,
    /// Current mouse position in global screen coordinates (logical pixels)
    pub screen_x: f32,
    pub screen_y: f32,
    /// Whether a mouse-down initiated a potential drag on a tab
    pub is_dragging: bool,
    /// Whether dragging has exceeded the movement threshold (5px)
    pub drag_active: bool,
    /// Whether the tab is currently dragged outside the tab bar strip
    pub is_dragging_out: bool,
    /// Current interpolated horizontal scroll offset of the tab strip (in pixels)
    pub scroll_offset: f32,
    /// Target horizontal scroll offset of the tab strip (in pixels) for smooth lerp animation
    pub scroll_target: f32,
    /// Index where the tab will be dropped within this window
    pub drop_target_index: Option<usize>,
    /// Position where mouse-down occurred (for drag threshold)
    pub drag_start_x: f32,
    pub drag_start_y: f32,
    /// Timestamp when mouse-down occurred
    pub drag_start_time: Option<std::time::Instant>,
    /// Per-tab horizontal visual offset (in pixels) that smoothly decays to 0.0 when tabs swap slots
    pub slot_shift_offsets: Vec<f32>,
    /// Newly added/docked tab entrance animation: `(tab_index, progress 0.0..1.0)`
    pub new_tab_anim: Option<(usize, f32)>,
    /// Target window when dragging a tab from this window over another open window's tab bar
    pub cross_window_target: Option<crate::ui::components::tab_interactions::CrossWindowTabTarget>,
    /// Incoming tab preview when ANOTHER window is dragging a tab over THIS window's tab bar:
    /// `(insert_index, tab_label, local_cursor_x)`
    pub external_drop_preview: Option<(usize, String, f32)>,
    /// Index of the tab currently hovered by the pointer (for hover preview card & file-drag auto-switch)
    pub hovered_tab_index: Option<usize>,
    /// Window X coordinate of the hovered tab's left edge (for anchoring the hover preview card)
    pub hovered_tab_left_x: f32,
    /// Timestamp when the pointer entered `hovered_tab_index`
    pub hovered_tab_since: Option<std::time::Instant>,
    /// Whether the rich tab hover preview card should be displayed
    pub show_tab_hover_card: bool,
    /// Tab index currently highlighted as a drop target for dragged files/folders
    pub file_drag_over_tab: Option<usize>,
    /// Whether the `+` (New Tab) button is currently highlighted as a drop target for dragged folders
    pub file_drag_over_new_tab_btn: bool,
    /// Throttler for mouse-wheel tab switching when tabs do not overflow
    pub wheel_switch_throttle: crate::ui::components::tab_interactions::TabScrollState,
}

impl std::fmt::Debug for TabDragState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TabDragState")
            .field("dragged_index", &self.dragged_index)
            .field("is_dragging", &self.is_dragging)
            .field("drag_active", &self.drag_active)
            .field("is_dragging_out", &self.is_dragging_out)
            .field("scroll_offset", &self.scroll_offset)
            .field("scroll_target", &self.scroll_target)
            .field("drop_target_index", &self.drop_target_index)
            .finish()
    }
}

impl Default for TabDragState {
    fn default() -> Self {
        Self {
            dragged_index: None,
            initial_index: None,
            grab_offset_x: 60.0,
            current_x: 0.0,
            current_y: 0.0,
            screen_x: 0.0,
            screen_y: 0.0,
            is_dragging: false,
            drag_active: false,
            is_dragging_out: false,
            scroll_offset: 0.0,
            scroll_target: 0.0,
            drop_target_index: None,
            drag_start_x: 0.0,
            drag_start_y: 0.0,
            drag_start_time: None,
            slot_shift_offsets: Vec::new(),
            new_tab_anim: None,
            cross_window_target: None,
            external_drop_preview: None,
            hovered_tab_index: None,
            hovered_tab_left_x: 40.0,
            hovered_tab_since: None,
            show_tab_hover_card: false,
            file_drag_over_tab: None,
            file_drag_over_new_tab_btn: false,
            wheel_switch_throttle: crate::ui::components::tab_interactions::TabScrollState::new(),
        }
    }
}

impl TabDragState {
    /// Reset active drag fields while preserving smooth scroll state and animations.
    pub fn clear_drag_only(&mut self) {
        self.dragged_index = None;
        self.initial_index = None;
        self.is_dragging = false;
        self.drag_active = false;
        self.is_dragging_out = false;
        self.drop_target_index = None;
        self.drag_start_time = None;
        self.cross_window_target = None;
    }

    /// Returns `true` while any tab drag, smooth tab scroll, slot shift, or new-tab entrance animation is active.
    pub fn has_active_animations(&self) -> bool {
        self.is_dragging
            || (self.scroll_target - self.scroll_offset).abs() > 0.25
            || self.slot_shift_offsets.iter().any(|s| s.abs() > 0.3)
            || self.new_tab_anim.is_some()
    }

    /// Tick smooth scroll interpolation, tab slot shift animations, and new-tab entrance animation.
    /// Returns `true` if any animation is still in flight and requires another frame.
    pub fn tick_animations(&mut self, dt: f32) -> bool {
        let mut active = false;
        let lerp_fast = 1.0 - (-22.0 * dt).exp();
        let lerp_scroll = 1.0 - (-18.0 * dt).exp();

        // 1. Smooth scroll offset -> scroll_target
        let scroll_diff = self.scroll_target - self.scroll_offset;
        if scroll_diff.abs() > 0.25 {
            self.scroll_offset += scroll_diff * lerp_scroll;
            active = true;
        } else if scroll_diff.abs() > 0.0 {
            self.scroll_offset = self.scroll_target;
        }

        // 2. Smooth neighbor slot shift offsets -> 0.0
        for shift in self.slot_shift_offsets.iter_mut() {
            if shift.abs() > 0.3 {
                *shift *= 1.0 - lerp_fast;
                active = true;
            } else {
                *shift = 0.0;
            }
        }

        // 3. New tab entrance animation -> 1.0
        if let Some((idx, mut p)) = self.new_tab_anim {
            p += dt * 7.5; // ~133ms entrance
            if p >= 1.0 {
                self.new_tab_anim = None;
            } else {
                self.new_tab_anim = Some((idx, p));
                active = true;
            }
        }

        active
    }
}

pub struct AppWindow {
    pub state: AppState,
    /// Index of the item currently being hovered (for hover-to-open timer)
    pub hover_item_index: Option<usize>,
    /// Hover tooltip state for file preview popup
    pub hover_tooltip: Option<HoverTooltipData>,
    /// Hover tooltip state for buttons and commands
    pub button_tooltip: Option<ButtonTooltipData>,
    /// Active button tooltip timer task
    pub button_tooltip_task: Option<Task<()>>,
    /// Hover tooltip state for sidebar items
    pub sidebar_tooltip: Option<SidebarTooltipData>,
    /// Key of the currently hovered sidebar item (prevents adjacent-row hover-leave races)
    pub sidebar_tooltip_key: Option<String>,
    /// Active sidebar tooltip timer task
    pub sidebar_tooltip_task: Option<Task<()>>,
    /// Lightweight hover label for context-menu toolbar buttons and classic
    /// rows: (text, cursor position). Set on row hover, cleared on leave and
    /// whenever the menu closes.
    pub menu_tip: Option<(String, Point<Pixels>)>,
    /// Active hover timer task — cancelled on mouse leave or re-hover
    pub hover_timer_task: Option<Task<()>>,
    /// Active tab hover timer task (for showing tab hover preview card or auto-switching on file drag)
    pub tab_hover_timer_task: Option<Task<()>>,
    /// In-flight context-menu background work (classic items load / invoke).
    pub menu_task: Option<Task<()>>,
    /// Pending submenu grace-close timer + its generation. Dropped/cancelled
    /// whenever the cursor re-enters a row or panel.
    pub submenu_grace: Option<Task<()>>,
    pub submenu_grace_gen: u64,
    /// Hover tracking to prevent race conditions during submenu travel
    pub submenu_panel_hovered: bool,
    pub submenu_row_hovered: bool,
    /// Pending submenu *switch* timer + generation (hover intent).
    pub submenu_intent: Option<Task<()>>,
    pub submenu_intent_gen: u64,
    /// Drag state for sidebar pinned item reordering
    pub sidebar_pinned_drag: Option<SidebarPinnedDragState>,
    /// Whether the zoom slider is currently being dragged.
    /// Stores (initial_click_y, initial_zoom_at_start_of_drag)
    pub zoom_drag_start: Option<(f32, f32)>,
    /// Column resize drag state (for Details view column headers)
    pub column_resize: Option<ColumnResizeState>,
    /// FPS counter state
    pub fps_last_time: Option<std::time::Instant>,
    pub fps_frame_count: u32,
    pub fps_current: f64,
    /// Previous frame instant (worst-frame / stutter tracking)
    pub fps_prev_frame: Option<std::time::Instant>,
    /// Worst single frame interval in the current fps window, in ms
    pub fps_worst_ms: f64,
    /// Frame-time tracker for frame-rate-independent scroll physics
    pub last_render_time: Option<std::time::Instant>,
    /// File system watcher for auto-refreshing the current folder (primary pane)
    pub file_watcher: Option<files_core::debounced_file_watcher::DebouncedFileWatcher>,
    /// Channel receiver for file system events (primary pane)
    pub file_event_rx:
        Option<tokio::sync::mpsc::UnboundedReceiver<crate::storage::storage::FileEvent>>,
    /// File system watcher for secondary pane (split view)
    pub file_watcher_secondary: Option<files_core::debounced_file_watcher::DebouncedFileWatcher>,
    /// Channel receiver for file system events (secondary pane)
    pub file_event_rx_secondary:
        Option<tokio::sync::mpsc::UnboundedReceiver<crate::storage::storage::FileEvent>>,
    /// Focus-out subscription (omnibar auto-dismiss).
    pub focus_out_subscription: Option<Subscription>,
    /// Window-bounds subscription
    pub bounds_subscription: Option<Subscription>,
    /// Settle-guard task
    pub settle_task: Option<Task<()>>,
    /// Previous dialog variant discriminant to trigger overlay entrance animations automatically
    pub prev_dialog_disc: Option<std::mem::Discriminant<DialogType>>,
    /// Previous `context_menu_gen` to re-trigger entrance animation when re-opening a context menu
    pub prev_context_menu_gen: u64,
    /// Previous `open_submenu` kind to trigger snappy submenu entrance animation
    pub prev_submenu_kind: Option<crate::ui::components::dialogs::SubmenuKind>,
    /// Timestamp of last file-watcher-triggered directory refresh (for burst debouncing)
    pub last_watcher_refresh: Option<std::time::Instant>,
    /// Cached signature for skipping redundant `WindowTabRegistry::upsert` calls per frame.
    pub last_registry_sig: Option<(i32, i32, i32, i32, i32, usize, usize, usize, i32)>,
    /// Last title written to the OS window (non-empty titles are required by
    /// third-party shells, Windows Alt+Tab labels, and accessibility tools).
    pub last_window_title: String,
    /// Previous open toolbar flyout id so opening/switching ribbon menus re-triggers entrance animations.
    pub prev_active_flyout: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn test_icon_cache_lru_cap_bounds_session_growth() {
        let cache = Arc::new(Mutex::new(lru::LruCache::new(
            NonZeroUsize::new(MAX_ICON_CACHE_ENTRIES).unwrap(),
        )));
        {
            let mut guard = cache.lock().unwrap();
            for i in 0..(MAX_ICON_CACHE_ENTRIES + 1_000) {
                guard.put(
                    FilesPath::new(format!("C:/dir/file_{:05}.txt", i)),
                    std::path::PathBuf::from(format!("C:/tmp/{}.png", i)),
                );
            }
            assert!(guard.len() <= MAX_ICON_CACHE_ENTRIES);
        }
    }

    #[test]
    fn test_icon_paths_for_dir_stays_within_active_directory() {
        let mut cache = lru::LruCache::new(NonZeroUsize::new(20_000).unwrap());
        for d in 0..10 {
            for i in 0..1_000 {
                cache.put(
                    FilesPath::new(format!("C:/dir_{}/file_{:04}.txt", d, i)),
                    std::path::PathBuf::from(format!("C:/tmp/{}_{}.png", d, i)),
                );
            }
        }
        for d in 0..10 {
            let dir = std::path::PathBuf::from(format!("C:/dir_{}", d));
            let view = icon_paths_for_dir(&cache, &dir);
            assert!(
                view.len() <= 1_000,
                "dir {} leaked {} entries",
                d,
                view.len()
            );
            assert!(view.keys().all(|p| p.as_path().parent() == Some(dir.as_path())));
        }
    }

    #[::core::prelude::rust_2024::test]
    fn test_button_highlight_trigger_check_and_expire() {
        use std::time::{Duration, Instant};

        assert_eq!(BUTTON_HIGHLIGHT_DURATION, Duration::from_millis(320));

        let mut highlighted: Option<(String, Instant)> = None;
        let t0 = Instant::now();

        assert!(!highlight_is_active(highlighted.as_ref(), "back", t0));
        assert!(!highlight_expire(&mut highlighted, t0));

        highlight_trigger(&mut highlighted, "back", t0);
        assert!(highlight_is_active(highlighted.as_ref(), "back", t0));
        assert!(!highlight_is_active(highlighted.as_ref(), "forward", t0));

        // Still active at 319 ms; must not expire early.
        let before_expiry = t0 + Duration::from_millis(319);
        assert!(highlight_is_active(
            highlighted.as_ref(),
            "back",
            before_expiry
        ));
        assert!(!highlight_expire(&mut highlighted, before_expiry));
        assert!(highlighted.is_some());

        // Inactive and expires once elapsed >= 320 ms.
        let at_expiry = t0 + Duration::from_millis(320);
        assert!(!highlight_is_active(highlighted.as_ref(), "back", at_expiry));
        assert!(highlight_expire(&mut highlighted, at_expiry));
        assert!(highlighted.is_none());

        // Subsequent expire is a no-op returning false.
        assert!(!highlight_expire(
            &mut highlighted,
            t0 + Duration::from_millis(500)
        ));
    }

    #[::core::prelude::rust_2024::test]
    fn test_button_highlight_retrigger_replaces_id_and_resets_timer() {
        use std::time::{Duration, Instant};

        let mut highlighted: Option<(String, Instant)> = None;
        let t0 = Instant::now();
        highlight_trigger(&mut highlighted, "nav_back", t0);

        let t1 = t0 + Duration::from_millis(250);
        highlight_trigger(&mut highlighted, "nav_forward", t1);

        // 350 ms after t0 (would have expired nav_back), only 100 ms after t1.
        let t2 = t0 + Duration::from_millis(350);
        assert!(!highlight_is_active(highlighted.as_ref(), "nav_back", t2));
        assert!(highlight_is_active(highlighted.as_ref(), "nav_forward", t2));
        assert!(!highlight_expire(&mut highlighted, t2));

        let t3 = t1 + Duration::from_millis(320);
        assert!(!highlight_is_active(highlighted.as_ref(), "nav_forward", t3));
        assert!(highlight_expire(&mut highlighted, t3));
        assert!(highlighted.is_none());
    }

    #[::core::prelude::rust_2024::test]
    fn test_sidebar_tooltip_data_construct_and_clone() {
        let data = SidebarTooltipData {
            title: "Local Disk (C:)".to_string(),
            subtitle: Some("NTFS".to_string()),
            usage_percent: Some(0.75),
            detail_line: Some("120 GB free of 480 GB".to_string()),
            position: gpui::point(gpui::px(16.0), gpui::px(96.0)),
        };
        let cloned = data.clone();
        assert_eq!(cloned.title, "Local Disk (C:)");
        assert_eq!(cloned.subtitle.as_deref(), Some("NTFS"));
        assert!(cloned.usage_percent.is_some_and(|p| (p - 0.75).abs() < f32::EPSILON));
        assert_eq!(
            cloned.detail_line.as_deref(),
            Some("120 GB free of 480 GB")
        );
        assert_eq!(cloned.position, gpui::point(gpui::px(16.0), gpui::px(96.0)));
    }

    #[test]
    fn test_trackpad_pinch_zoom_clamping() {
        assert!((TrackpadGestureState::compute_pinch_zoom(0.5, 0.2) - 0.63).abs() < 1e-5);
        assert!((TrackpadGestureState::compute_pinch_zoom(0.5, -0.2) - 0.37).abs() < 1e-5);
        assert_eq!(TrackpadGestureState::compute_pinch_zoom(0.95, 1.0), 1.0);
        assert_eq!(TrackpadGestureState::compute_pinch_zoom(0.05, -1.0), 0.0);
    }

    #[test]
    fn test_trackpad_horizontal_swipe_detection_and_cooldown() {
        use std::time::{Duration, Instant};

        let mut g = TrackpadGestureState::default();
        let t0 = Instant::now();

        assert_eq!(g.feed_horizontal_swipe(0.0, 0.0, gpui::TouchPhase::Started, t0), None);
        // Below threshold
        assert_eq!(g.feed_horizontal_swipe(40.0, 2.0, gpui::TouchPhase::Moved, t0), None);
        // Crosses threshold -> swipe right => Navigate Back (Some(true))
        assert_eq!(g.feed_horizontal_swipe(60.0, 2.0, gpui::TouchPhase::Moved, t0), Some(true));
        // Duplicate move in same gesture does not re-trigger
        assert_eq!(g.feed_horizontal_swipe(60.0, 0.0, gpui::TouchPhase::Moved, t0), None);
        // End resets gesture accumulators
        assert_eq!(g.feed_horizontal_swipe(0.0, 0.0, gpui::TouchPhase::Ended, t0), None);
        assert_eq!(g.swipe_accum_x, 0.0);
        assert!(!g.swipe_triggered);

        // Cooldown suppresses immediate re-trigger
        let t_soon = t0 + Duration::from_millis(100);
        assert_eq!(g.feed_horizontal_swipe(-120.0, 0.0, gpui::TouchPhase::Moved, t_soon), None);

        // Diagonal scroll is rejected
        let t_later = t0 + Duration::from_millis(500);
        assert_eq!(g.feed_horizontal_swipe(0.0, 0.0, gpui::TouchPhase::Started, t_later), None);
        assert_eq!(g.feed_horizontal_swipe(-100.0, 90.0, gpui::TouchPhase::Moved, t_later), None);

        // Swipe left after cooldown => Navigate Forward (Some(false))
        assert_eq!(g.feed_horizontal_swipe(0.0, 0.0, gpui::TouchPhase::Started, t_later), None);
        assert_eq!(g.feed_horizontal_swipe(-100.0, 5.0, gpui::TouchPhase::Moved, t_later), Some(false));
    }

    #[test]
    fn test_snapshot_cache_key_normalizes_trailing_separators() {
        let a = snapshot_cache_key(&FilesPath::new("C:\\Users\\Demo\\"));
        let b = snapshot_cache_key(&FilesPath::new("C:\\Users\\Demo"));
        assert_eq!(a, b);
        #[cfg(windows)]
        {
            let c = snapshot_cache_key(&FilesPath::new("c:\\users\\demo\\"));
            assert_eq!(a, c);
            let root = snapshot_cache_key(&FilesPath::new("C:\\"));
            assert_eq!(root.to_string_lossy(), "c:\\");
        }
    }

    #[test]
    fn test_icon_paths_for_dir_indexed_eviction_and_lookup() {
        let mut cache = lru::LruCache::new(NonZeroUsize::new(3).unwrap());
        let mut dir_index = IconDirIndex::default();

        put_icon_cache_entry(
            &mut cache,
            &mut dir_index,
            FilesPath::new("C:/a/1.txt"),
            std::path::PathBuf::from("1.png"),
        );
        put_icon_cache_entry(
            &mut cache,
            &mut dir_index,
            FilesPath::new("C:/a/2.txt"),
            std::path::PathBuf::from("2.png"),
        );
        put_icon_cache_entry(
            &mut cache,
            &mut dir_index,
            FilesPath::new("C:/b/3.txt"),
            std::path::PathBuf::from("3.png"),
        );
        // Adding 4th entry evicts C:/a/1.txt
        put_icon_cache_entry(
            &mut cache,
            &mut dir_index,
            FilesPath::new("C:/b/4.txt"),
            std::path::PathBuf::from("4.png"),
        );

        let a_view = icon_paths_for_dir_indexed(&cache, &dir_index, std::path::Path::new("C:/a"));
        assert_eq!(a_view.len(), 1);
        assert!(a_view.contains_key(&FilesPath::new("C:/a/2.txt")));

        let b_view = icon_paths_for_dir_indexed(&cache, &dir_index, std::path::Path::new("C:/b"));
        assert_eq!(b_view.len(), 2);

        pop_icon_cache_entry(&mut cache, &mut dir_index, &FilesPath::new("C:/a/2.txt"));
        assert!(!dir_index.contains_key(std::path::Path::new("C:/a")));

        clear_icon_cache(&mut cache, &mut dir_index);
        assert!(cache.is_empty());
        assert!(dir_index.is_empty());
    }
}
