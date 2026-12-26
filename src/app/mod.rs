use crate::app_state;
use crate::config::config::{SortBy, ViewMode};
use crate::core::navigation_manager::PaneLayout;
use crate::core::navigation_service::NavigationService;
use crate::core::path_util::FilesPath;
use crate::domain::extended_metadata::ExtendedMetadataExtractor;
use crate::domain::git_service::GitService;
use crate::domain::metadata::FileItem;
use crate::storage::storage::FileType;
use crate::ui::components::dialogs::DialogType;
use crate::ui::views::main_view::{
    ColumnResizeState, DetailsPaneCache,
    MainViewState,
};
pub use app_state::{
    icons_cache_dir, AppState, AppWindow, ButtonTooltipData, HoverTooltipData, SidebarDragState,
    SidebarPinnedDragState, SidebarTooltipData, TagState,
};
use gpui::*;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// Round-robin cursor for background thumbnail trickle-fill (see load_icons).
/// Guarantees every item eventually gets queued even if viewport tracking
/// ever reports a stale range — the viewport slice always goes first.
static TRICKLE_CURSOR: AtomicUsize = AtomicUsize::new(0);
use std::sync::Arc;


mod icons_tooltips_dispatch;
mod keyboard;
mod omnibar_search;
mod selection;
mod tabs;
mod watchers_scroll;

impl AppWindow {
    pub fn new(
        state: AppState,
        mut rx: tokio::sync::mpsc::UnboundedReceiver<crate::core::progress::JobUpdate>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut window_view = Self {
            state,
            last_window_title: "Files".to_string(),
            hover_item_index: None,
            hover_tooltip: None,
            button_tooltip: None,
            button_tooltip_task: None,
            sidebar_tooltip: None,
            sidebar_tooltip_key: None,
            sidebar_tooltip_task: None,
            menu_tip: None,
            hover_timer_task: None,
            tab_hover_timer_task: None,
            menu_task: None,
            submenu_grace: None,
            submenu_grace_gen: 0,
            submenu_panel_hovered: false,
            submenu_row_hovered: false,
            submenu_intent: None,
            submenu_intent_gen: 0,
            sidebar_pinned_drag: None,
            zoom_drag_start: None,
            column_resize: None,
            fps_last_time: None,
            fps_frame_count: 0,
            fps_current: 0.0,
            fps_prev_frame: None,
            fps_worst_ms: 0.0,
            last_render_time: None,
            file_watcher: None,
            file_event_rx: None,
            file_watcher_secondary: None,
            file_event_rx_secondary: None,
            focus_out_subscription: None,
            bounds_subscription: None,
            settle_task: None,
            prev_dialog_disc: None,
            prev_context_menu_gen: 0,
            prev_submenu_kind: None,
            last_watcher_refresh: None,
            last_registry_sig: None,
            prev_active_flyout: None,
        };
        let _initial_path = window_view.state.main_view.primary_path.clone();

        let show_chk = window_view.state.settings.read(cx).config.preferences.show_checkboxes_when_selecting;
        if show_chk {
            window_view.state.main_view.selection_mode = crate::ui::views::main_view::SelectionMode::Checkbox;
            window_view.state.secondary_view.selection_mode = crate::ui::views::main_view::SelectionMode::Checkbox;
        }

        window_view.state.secondary_file_items =
            cx.new(|_| crate::ui::views::main_view::FileItems::default());

        // Bounded GPU image cache for file-view thumbnails (replaces GPUI's
        // never-evicting global cache for our tiles; see bounded_image_cache).
        let thumb_limit = window_view
            .state
            .settings
            .read(cx)
            .config
            .experimental
            .thumbnail_cache_size_limit;
        window_view.state.image_cache = Some(cx.new(|_| {
            crate::ui::components::bounded_image_cache::BoundedImageCache::new(
                crate::ui::components::bounded_image_cache::gpu_cache_capacity_for_limit(
                    thumb_limit,
                ),
            )
        }));

        // Give the native window a title immediately. GPUI creates the HWND with
        // an empty title when `titlebar: None`, which makes shells that filter
        // top-level windows by `GetWindowTextW` (including Smooth) drop the
        // window from their taskbar and Alt+Tab lists entirely.
        _window.set_window_title("Files");

        // Capture Win32 HWND for this window
        #[cfg(windows)]
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(h) = _window.window_handle()
                && let RawWindowHandle::Win32(w) = h.as_raw() {
                    window_view.state.window_hwnd = w.hwnd.get();
                }
        }

        // Restore tabs from saved session ONLY for the initial startup window (window_id == 1)
        // and never in File Picker mode.
        // Secondary windows spawned via "Move tab to new window" or drag-out keep their own TabState!
        let is_primary_launch_window =
            window_view.state.window_id == 1 && window_view.state.picker.is_none();
        if let Some(ref picker) = window_view.state.picker {
            window_view.state.main_view.pane_type = crate::ui::views::main_view::PaneType::Single;
            window_view.state.main_view.picker_folders_only = picker.config.mode.is_folder_only();
            window_view.state.main_view.picker_allowed_extensions =
                picker.active_filter_extensions();
        }
        let (restored, start_tray) = {
            let config = window_view.state.settings.read(cx);
            crate::core::file_tools::set_trigger_mode(
                &config.config.experimental.file_tools_trigger_mode,
            );
            let tray_on = is_primary_launch_window
                && config.config.experimental.show_system_tray_icon;
            let session = &config.config.session;
            let should_restore_tabs = is_primary_launch_window
                && !session.open_tabs.is_empty()
                && session.startup_mode != "home"
                && session.startup_mode != "specific_pages";
            let res = if should_restore_tabs {
                let new_tabs: Vec<crate::core::navigation_manager::TabState> = session
                    .open_tabs
                    .iter()
                    .map(|t| {
                        let path = crate::core::path_util::FilesPath::new(&t.path);
                        let mut ts = crate::core::navigation_manager::TabState::new_with_zoom(
                            path,
                            t.view_mode,
                            t.zoom_level,
                        );
                        ts.secondary_pane_path = t
                            .secondary_pane_path
                            .as_ref()
                            .map(crate::core::path_util::FilesPath::new);
                        ts
                    })
                    .collect();

                let active_index = session.active_tab_index.min(new_tabs.len() - 1);

                // Restore pane layout and active pane from saved strings
                let pane_layout = match session.pane_layout.as_str() {
                    "horizontal" => crate::core::navigation_manager::PaneLayout::Horizontal,
                    "vertical" => crate::core::navigation_manager::PaneLayout::Vertical,
                    _ => crate::core::navigation_manager::PaneLayout::Single,
                };
                let active_pane = match session.active_pane.as_str() {
                    "secondary" => crate::core::navigation_manager::PaneFocus::Secondary,
                    _ => crate::core::navigation_manager::PaneFocus::Primary,
                };

                window_view.state.navigation.update(cx, |nav, _cx| {
                    nav.tabs.tabs = new_tabs;
                    nav.tabs.active_tab_index = active_index;
                    nav.tabs.closed_tabs.clear();
                    nav.pane_layout = pane_layout;
                    nav.active_pane = active_pane;
                });

                // Sync main_view's pane_type to match restored pane layout
                window_view.state.main_view.pane_type = match pane_layout {
                    crate::core::navigation_manager::PaneLayout::Single => {
                        crate::ui::views::main_view::PaneType::Single
                    }
                    _ => crate::ui::views::main_view::PaneType::Dual,
                };

                true // restored
            } else {
                false
            };
            (res, tray_on)
        };

        if start_tray {
            let tray_mgr = window_view.state.tray_manager.clone();
            cx.background_executor()
                .spawn(async move {
                    if let Err(e) = tray_mgr.lock().initialize("Files-Rust") {
                        tracing::warn!("System tray startup init failed: {}", e);
                    }
                })
                .detach();
        }

        if restored {
            // Navigate to the active restored tab's path
            let active_path = window_view
                .state
                .navigation
                .read(cx)
                .tabs
                .active_tab()
                .path
                .clone();
            window_view.state.main_view.primary_path = active_path.clone();
            window_view.navigate_pane(
                active_path,
                crate::core::navigation_manager::PaneFocus::Primary,
                cx,
            );
            if window_view.state.main_view.pane_type
                == crate::ui::views::main_view::PaneType::Dual
            {
                window_view.sync_secondary_pane_on_split(cx);
            }

            // After restoring, also set the zoom level from the saved tab unless folder view is locked
            if !window_view.state.main_view.view_lock_enabled {
                let restored_zoom = window_view
                    .state
                    .navigation
                    .read(cx)
                    .tabs
                    .active_tab()
                    .zoom_level;
                window_view.state.main_view.zoom_level = restored_zoom;
            }

            // Ensure the session service path matches restored active tab
            let session_path = window_view.state.navigation.read(cx).active_pane_path();
            window_view
                .state
                .session_service
                .set_last_path(session_path.to_string_lossy().as_ref());
            window_view.load_tab_thumbnails(cx);
        } else {
            // Secondary window or fresh session: sync from the window's own NavigationState
            window_view.sync_active_tab_to_views(cx);
            window_view.load_tab_thumbnails(cx);
        }

        // Crash detection: silently restore without showing dialog
        if window_view.state.session_service.detect_crash() {
            tracing::warn!(
                "Previous session crashed (consecutive crashes: {}). Silently restoring...",
                window_view.state.session_service.crash_count()
            );
        }

        // Start a new session (marks clean_shutdown=false until end_session)
        window_view.state.session_service.start_session();

        // Splash auto-dismiss timer removed (splash disabled)
        // Dismiss omnibar when window loses focus (e.g. user clicks outside the app).
        // Attach on_focus_out directly to `main_focus` so focus loss actually fires.
        {
            let focus = cx.focus_handle();
            window_view.state.main_focus = Some(focus.clone());
            window_view.state.breadcrumb_focus = Some(cx.focus_handle());
            window_view.state.pending_focus_main = true;
            let sub = cx.on_focus_out(&focus, _window, move |this, _event, _window, cx| {
                // Pointer capture is lost with focus: a drag (scrollbar,
                // resize, tab, sidebar) would otherwise stick forever since
                // its mouse-up never arrives. Cancel first, then dismiss.
                this.cancel_pointer_tracking(cx);
                if this.state.keytips_visible {
                    this.state.keytips_visible = false;
                    cx.notify();
                }
                this.dismiss_omnibar(cx);
            });
            window_view.focus_out_subscription = Some(sub);
        }

        // Re-render on every window geometry change (resize, maximize,
        // unmaximize, monitor move). cx.notify() alone only marks dirty — if
        // the frame loop is asleep (no input since the drag settled) nothing
        // pumps it, so the window sits on a mid-drag frame until an unrelated
        // event repaints. Spawning a no-op foreground task posts a real
        // Win32 message (WM_GPUI_TASK_DISPATCHED_ON_MAIN_THREAD), which
        // wakes the loop; it then sees the dirty flag and paints the final
        // size. (window.request_animation_frame() cannot be used here — it
        // requires an active render and panics outside one.)
        // Settle guard: bounds changes that land mid-draw can be swallowed
        // (GPUI drops the invalidation while drawing), losing the final
        // frame. Re-arm a single 500ms timer on every change — only the
        // timer for the LAST change fires, re-rendering + forcing a real OS
        // repaint so the final geometry always lands.
        {
            let sub = cx.observe_window_bounds(_window, move |this, win, cx| {
                if let Some(os_maximized) =
                    crate::wallpaper_mica::is_hwnd_maximized(this.state.window_hwnd)
                {
                    this.state.is_maximized = os_maximized;
                }
                let b_size = win.bounds().size;
                let vp_size = win.viewport_size();
                if (f32::from(b_size.width) - f32::from(vp_size.width)).abs() > 1.0
                    || (f32::from(b_size.height) - f32::from(vp_size.height)).abs() > 1.0
                {
                    crate::wallpaper_mica::sync_window_size_for(this.state.window_hwnd);
                }
                cx.notify();
                cx.spawn(async move |_, _| {}).detach();
                this.settle_task.take();
                let task = cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(500))
                        .await;
                    let mut hwnd_raw = 0isize;
                    let updated = this
                        .update(cx, |this, cx| {
                            hwnd_raw = this.state.window_hwnd;
                            if let Some(os_maximized) =
                                crate::wallpaper_mica::is_hwnd_maximized(hwnd_raw)
                            {
                                this.state.is_maximized = os_maximized;
                            }
                            cx.notify();
                        })
                        .is_ok();
                    tracing::debug!(
                        "settle-guard fired updated={} hwnd_set={}",
                        updated,
                        hwnd_raw != 0 || crate::wallpaper_mica::main_hwnd_set()
                    );
                    // Belt and braces: a real OS repaint heals a stuck
                    // mid-drag frame even if GPUI's pump already drained.
                    crate::wallpaper_mica::force_repaint_for(hwnd_raw);
                });
                this.settle_task = Some(task);
            });
            window_view.bounds_subscription = Some(sub);
        }

        // Progress listener: forwards engine JobUpdates to the status center.
        // Drain-per-wake (one re-render per burst, not per update) and no
        // entity is held across an await, avoiding the lease conflicts that
        // got the previous version commented out.
        {
            let this_weak = cx.weak_entity();
            let mut async_cx = cx.to_async();
            cx.foreground_executor()
                .spawn(async move {
                    while let Some(first) = rx.recv().await {
                        let mut pending = vec![first];
                        while let Ok(u) = rx.try_recv() {
                            pending.push(u);
                        }
                        this_weak
                            .update(&mut async_cx, |this, cx| {
                                for update in pending {
                                    this.handle_job_update(update, cx);
                                }
                            })
                            .ok();
                    }
                })
                .detach();
        }

        // Load persistent folder-size index and cached global name index on a background thread
        if is_primary_launch_window {
            std::thread::spawn(|| {
                crate::storage::folder_size::ensure_persistent_cache_loaded();
                let idx_path = crate::domain::name_index::default_index_cache_path();
                if idx_path.is_file() {
                    let mut idx = crate::domain::name_index::global_name_index().write();
                    let _ = idx.load_from_disk(&idx_path);
                }
            });
        }

        let expanded_on_start: Vec<FilesPath> = window_view
            .state
            .sidebar
            .expanded_paths
            .iter()
            .cloned()
            .collect();
        {
            let weak_init = cx.weak_entity();
            let mut async_cx = cx.to_async();
            cx.foreground_executor()
                .spawn(async move {
                    let _ = weak_init.update(&mut async_cx, |this, cx| {
                        for p in expanded_on_start {
                            this.load_sidebar_tree_children(p, cx);
                        }
                        this.load_sidebar_shell_icons(cx);
                    });
                })
                .detach();
        }

        // Background 10s drive capacity & hot-plug refresh so Home drive bars stay live
        {
            let mut poll_cx = cx.to_async();
            cx.spawn(move |this_weak: WeakEntity<Self>, _: &mut AsyncApp| async move {
                loop {
                    poll_cx
                        .background_executor()
                        .timer(std::time::Duration::from_secs(10))
                        .await;
                    let still_alive = this_weak
                        .update(&mut poll_cx, |this, cx| {
                            if matches!(
                                this.state.main_view.target,
                                crate::ui::views::types::ViewTarget::Home
                                    | crate::ui::views::types::ViewTarget::ThisPc
                            ) {
                                this.refresh_drives_async(cx);
                            }
                        })
                        .is_ok();
                    if !still_alive {
                        break;
                    }
                }
            })
            .detach();
        }

        // Hydrate drives, cloud drives, WSL distros, and Quick Access pins asynchronously
        // so startup never blocks or spawns subprocesses on the UI thread.
        window_view.hydrate_sidebar_and_drives_async(is_primary_launch_window, cx);

        window_view
    }

    /// Cancel all active pointer-tracking states (drag scroll, column
    /// resize, zoom drag, tab drag, sidebar resize/reorder drags).
    /// Called on window focus loss: without this, a drag in progress sticks
    /// forever because its mouse-up is delivered to another app (or never).
    pub fn cancel_pointer_tracking(&mut self, cx: &mut Context<Self>) {
        self.state.main_view.bouncy_scroll.release();
        self.state.secondary_view.bouncy_scroll.release();
        self.state.main_view.finish_live_lasso();
        self.state.secondary_view.finish_live_lasso();
        self.state.main_view.dual_pane_resize_start = None;
        self.column_resize = None;
        self.zoom_drag_start = None;
        self.sidebar_pinned_drag = None;
        self.state.sidebar.resize_start_x = None;
        self.state.sidebar.resize_start_width = None;
        self.state.sidebar.drag_section_idx = None;
        self.state.sidebar.drag_item = None;
        self.state.main_view.drag_state = crate::ui::views::types::DragState::default();
        // Tab strip drag: preserve scroll position, drop the drag and clear cross-window previews.
        self.clear_external_drop_preview_on_target(cx);
        self.state.tab_drag.clear_drag_only();
        self.clear_tab_hover(cx);
        cx.notify();
    }

    pub(super) fn handle_job_update(
        &mut self,
        update: crate::core::progress::JobUpdate,
        cx: &mut Context<Self>,
    ) {
        use crate::core::progress::JobUpdate;
        match update {
            JobUpdate::UpdateStatus(id, status) => {
                self.state.status_center.update_job(id, status);
            }
            JobUpdate::UpdateJob(job) => {
                self.state.status_center.upsert_job(job);
            }
            JobUpdate::Complete(id) => {
                self.state.status_center.complete_job(id);
            }
            JobUpdate::Fail(id, reason) => {
                self.state.status_center.fail_job(id, reason);
            }
            JobUpdate::NewJob(job) => {
                self.state.status_center.add_job(job);
            }
        }
        self.sync_status_center_dialog();
        self.sync_taskbar_progress();
        cx.notify();
    }

    /// Synchronize the open `DialogType::StatusCenter` snapshot with `self.state.status_center`.
    pub fn sync_status_center_dialog(&mut self) {
        if let Some(DialogType::StatusCenter {
            active_operations,
            expanded,
            notifications,
            conflicts,
            active_filter,
            selected_index,
            ..
        }) = self.state.active_dialog.as_mut()
        {
            *active_operations = self.state.status_center.jobs.clone();
            *expanded = self.state.status_center.expanded.clone();
            *notifications = self.state.status_center.notifications.clone();
            *conflicts = self.state.status_center.conflicts.clone();
            *active_filter = self.state.status_center.active_filter;
            *selected_index = self.state.status_center.selected_index;
        }
    }

    /// Look up a localized UI string for the active locale (falls back to `en` then `key`).
    pub fn tr(&self, key: &str, cx: &gpui::App) -> String {
        self.state.localization.read(cx).t_ref(key)
    }

    /// Look up a localized UI string with Fluent arguments for the active locale.
    pub fn tr_args(&self, key: &str, args: &[(&str, &str)], cx: &gpui::App) -> String {
        self.state.localization.read(cx).t_ref_with_args(key, args)
    }

    /// Synchronize Windows Taskbar button progress bar (`ITaskbarList3`) with `StatusCenterState`.
    pub(super) fn sync_taskbar_progress(&self) {
        if self.state.window_hwnd == 0 {
            return;
        }
        use crate::platform::taskbar_service::{
            TaskbarProgressService, TaskbarProgressState,
        };
        let service = TaskbarProgressService::new();
        service.set_hwnd(self.state.window_hwnd);
        if let Some(prog) = self.state.status_center.aggregate_progress() {
            let pct = (prog * 100.0).round() as u64;
            let any_paused = self
                .state
                .status_center
                .jobs
                .iter()
                .any(|j| j.is_paused());
            if any_paused {
                let _ = service.set_paused(pct);
            } else if self.state.status_center.has_error() {
                let _ = service.set_error(pct.max(10));
            } else {
                let _ = service.set_normal(pct);
            }
        } else {
            let _ = service.set_state(TaskbarProgressState::None);
        }
    }

    /// Toggle the Status & Notification Center flyout open or closed.
    pub fn toggle_status_center(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(
            self.state.active_dialog,
            Some(DialogType::StatusCenter { .. })
        ) {
            self.state.status_center.is_open = false;
            self.close_dialog(cx);
            return;
        }
        self.state.status_center.is_open = true;
        self.state.status_center.mark_all_read();
        let vp = window.viewport_size();
        let pos = gpui::Point {
            x: px((f32::from(vp.width) - 424.0).max(8.0)),
            y: px(88.0),
        };
        self.state.active_dialog = Some(DialogType::StatusCenter {
            active_operations: self.state.status_center.jobs.clone(),
            expanded: self.state.status_center.expanded.clone(),
            notifications: self.state.status_center.notifications.clone(),
            conflicts: self.state.status_center.conflicts.clone(),
            active_filter: self.state.status_center.active_filter,
            selected_index: self.state.status_center.selected_index,
            position: Some(pos),
        });
        cx.notify();
    }

    /// Toggle Pause / Resume on a running transfer job in `ProgressEngine`.
    pub fn toggle_pause_job(&mut self, id: uuid::Uuid, cx: &mut Context<Self>) {
        let _paused = self.state.progress_engine.toggle_pause(id);
        self.sync_status_center_dialog();
        self.sync_taskbar_progress();
        cx.notify();
    }

    /// Commit any active rename across primary or secondary pane if in progress
    pub fn commit_rename_if_active(&mut self, cx: &mut Context<Self>) {
        if self.state.main_view.renaming_index.is_some()
            || self.state.secondary_view.renaming_index.is_some()
        {
            self.commit_rename(cx);
        }
    }
}

impl AppWindow {
    /// True whenever any text input (inline rename, Omnibar, Settings search/tag, or dialog textbox)
    /// is actively receiving keystrokes so global tab/pane navigation shortcuts don't steal Shift/Ctrl+Arrow.
    pub fn is_any_text_input_active(&self) -> bool {
        if self.state.nav_bar.is_focused() {
            return true;
        }
        if self.state.main_view.renaming_index.is_some()
            || self.state.secondary_view.renaming_index.is_some()
        {
            return true;
        }
        if matches!(
            self.state.main_view.target,
            crate::ui::views::main_view::ViewTarget::Settings
        ) && (self.state.settings_ui.search_focused
            || self.state.settings_ui.actions_search_focused
            || self.state.settings_ui.is_creating_tag)
        {
            return true;
        }
        if self
            .state
            .picker
            .as_ref()
            .is_some_and(|p| p.name_input_focused)
        {
            return true;
        }
        match self.state.active_dialog {
            Some(
                DialogType::AddItem { .. }
                | DialogType::Rename { .. }
                | DialogType::CreateArchive { .. }
                | DialogType::CreateShortcut { .. }
                | DialogType::CloneRepo { .. },
            ) => true,
            Some(DialogType::DecompressArchive { ref state }) => state.focused_field.is_some(),
            Some(DialogType::CustomProperties { ref state }) => state.focused_input.is_some(),
            _ => false,
        }
    }

    pub(super) fn refresh_dialog_path_completions(&mut self, cx: &mut Context<Self>) {
        use crate::ui::components::dialogs::DialogType;
        use crate::ui::dialog_services::custom_properties_dialog::PropertiesInputField;
        use crate::ui::dialog_services::decompress_dialog::DecompressInputField;

        #[derive(Clone, Copy)]
        enum DialogPathTarget {
            DecompressDest,
            PropertiesField(PropertiesInputField),
        }

        let (raw, dirs_only, target) = match &self.state.active_dialog {
            Some(DialogType::DecompressArchive { state })
                if state.focused_field == Some(DecompressInputField::Destination) =>
            {
                (
                    state.destination_input.text.clone(),
                    true,
                    DialogPathTarget::DecompressDest,
                )
            }
            Some(DialogType::CustomProperties { state }) => {
                let Some(field) = state.focused_input else {
                    return;
                };
                match field {
                    PropertiesInputField::ShortcutWorkingDir => (
                        state.input_ref(field).text.clone(),
                        true,
                        DialogPathTarget::PropertiesField(field),
                    ),
                    PropertiesInputField::ShortcutTarget | PropertiesInputField::CustomIconPath => {
                        (
                            state.input_ref(field).text.clone(),
                            false,
                            DialogPathTarget::PropertiesField(field),
                        )
                    }
                    _ => return,
                }
            }
            _ => return,
        };

        let trimmed = raw.trim();
        let last_sep = trimmed.rfind(['\\', '/']);
        let Some(sep_idx) = last_sep else {
            match &mut self.state.active_dialog {
                Some(DialogType::DecompressArchive { state }) => {
                    state.destination_input.clear_completions();
                }
                Some(DialogType::CustomProperties { state }) => {
                    if let DialogPathTarget::PropertiesField(f) = target {
                        state.input_mut(f).clear_completions();
                    }
                }
                _ => {}
            }
            return;
        };

        let dir_prefix = &trimmed[..=sep_idx];
        let name_prefix = &trimmed[sep_idx + 1..];
        let search_dir = std::path::PathBuf::from(dir_prefix);
        let dir_prefix_owned = dir_prefix.to_string();
        let name_prefix_lower = name_prefix.to_ascii_lowercase();
        let raw_expected = raw.clone();

        let this_weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().clone();
        cx.foreground_executor()
            .spawn(async move {
                let candidates = bg
                    .spawn(async move {
                        let Ok(entries) = std::fs::read_dir(&search_dir) else {
                            return Vec::new();
                        };
                        let mut matches: Vec<(bool, String)> = Vec::new();
                        for entry in entries.flatten() {
                            let is_dir = entry
                                .file_type()
                                .map(|ft| ft.is_dir())
                                .unwrap_or(false);
                            if dirs_only && !is_dir {
                                continue;
                            }
                            let name = entry.file_name().to_string_lossy().to_string();
                            if name_prefix_lower.is_empty()
                                || name.to_ascii_lowercase().starts_with(&name_prefix_lower)
                            {
                                let mut candidate = format!("{}{}", dir_prefix_owned, name);
                                if is_dir && !candidate.ends_with(['\\', '/']) {
                                    candidate.push(std::path::MAIN_SEPARATOR);
                                }
                                matches.push((is_dir, candidate));
                            }
                        }
                        matches.sort_by(|a, b| {
                            b.0.cmp(&a.0)
                                .then_with(|| a.1.to_ascii_lowercase().cmp(&b.1.to_ascii_lowercase()))
                        });
                        matches.into_iter().take(24).map(|(_, p)| p).collect::<Vec<_>>()
                    })
                    .await;

                let _ = this_weak.update(&mut async_cx, |this, cx| {
                    let applied = match (&mut this.state.active_dialog, target) {
                        (
                            Some(DialogType::DecompressArchive { state }),
                            DialogPathTarget::DecompressDest,
                        ) if state.destination_input.text == raw_expected => {
                            state.destination_input.set_completions(candidates);
                            true
                        }
                        (
                            Some(DialogType::CustomProperties { state }),
                            DialogPathTarget::PropertiesField(f),
                        ) if state.input_ref(f).text == raw_expected => {
                            state.input_mut(f).set_completions(candidates);
                            true
                        }
                        _ => false,
                    };
                    if applied {
                        cx.notify();
                    }
                });
            })
            .detach();
    }

    pub(crate) fn sync_after_text_input_change(&mut self) {
        if self.state.nav_bar.text_input.dragging || self.state.nav_bar.is_focused() {
            self.state.nav_bar.sync_mode_from_text_input();
        }
        self.state.settings_ui.sync_from_inputs();
        match self.state.active_dialog {
            Some(DialogType::DecompressArchive { ref mut state }) => {
                state.sync_destination_from_text();
                state.sync_password_from_input();
            }
            Some(DialogType::CustomProperties { ref mut state }) => {
                state.sync_inputs_to_fields();
            }
            _ => {}
        }
    }

    pub(super) fn find_dragging_text_input_mut(
        &mut self,
    ) -> Option<&mut crate::ui::components::text_input::TextInputState> {
        if self.state.main_view.rename_input.dragging {
            return Some(&mut self.state.main_view.rename_input);
        }
        if self.state.secondary_view.rename_input.dragging {
            return Some(&mut self.state.secondary_view.rename_input);
        }
        if self.state.nav_bar.text_input.dragging {
            return Some(&mut self.state.nav_bar.text_input);
        }
        if self.state.settings_ui.search_input.dragging {
            return Some(&mut self.state.settings_ui.search_input);
        }
        if self.state.settings_ui.actions_search_input.dragging {
            return Some(&mut self.state.settings_ui.actions_search_input);
        }
        if self.state.settings_ui.new_tag_input.dragging {
            return Some(&mut self.state.settings_ui.new_tag_input);
        }
        if let Some(ref mut picker) = self.state.picker
            && picker.name_input.dragging
        {
            return Some(&mut picker.name_input);
        }
        match self.state.active_dialog {
            Some(DialogType::AddItem { ref mut input, .. }) => {
                if input.dragging {
                    return Some(input);
                }
            }
            Some(DialogType::Rename { ref mut input, .. }) => {
                if input.dragging {
                    return Some(input);
                }
            }
            Some(DialogType::DecompressArchive { ref mut state }) => {
                if state.destination_input.dragging {
                    return Some(&mut state.destination_input);
                }
                if state.password_input.dragging {
                    return Some(&mut state.password_input);
                }
            }
            Some(DialogType::CustomProperties { ref mut state }) => {
                use crate::ui::dialog_services::custom_properties_dialog::PropertiesInputField;
                for f in [
                    PropertiesInputField::ItemName,
                    PropertiesInputField::HashCompare,
                    PropertiesInputField::ShortcutTarget,
                    PropertiesInputField::ShortcutArgs,
                    PropertiesInputField::ShortcutWorkingDir,
                    PropertiesInputField::ShortcutComment,
                    PropertiesInputField::CustomIconPath,
                ] {
                    if state.input_ref(f).dragging {
                        return Some(state.input_mut(f));
                    }
                }
            }
            _ => {}
        }
        None
    }

    pub fn apply_active_text_drag_move(
        &mut self,
        x: f32,
        y: f32,
        pressed_left: bool,
        win: &mut gpui::Window,
    ) -> bool {
        if !pressed_left {
            return self.finish_active_text_drag();
        }
        if let Some(ti) = self.find_dragging_text_input_mut() {
            ti.apply_pointer_drag_cached(x, y, win);
            self.sync_after_text_input_change();
            return true;
        }
        false
    }

    pub fn finish_active_text_drag(&mut self) -> bool {
        if let Some(ti) = self.find_dragging_text_input_mut() {
            ti.dragging = false;
            if ti.selection_anchor == Some(ti.cursor) {
                ti.selection_anchor = None;
            }
            self.sync_after_text_input_change();
            return true;
        }
        false
    }

    /// Open the Properties dialog for the currently selected item(s) or current folder (Alt+Enter).
    pub fn open_properties_for_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(crate::ui::components::dialogs::DialogType::ContextMenu {
            selected_paths,
            ..
        }) = self.state.active_dialog.as_ref()
            && matches!(
                self.state.main_view.target,
                crate::ui::views::types::ViewTarget::DiskUsage(_)
            )
            && !selected_paths.is_empty()
        {
            let paths = selected_paths.clone();
            self.open_properties_for_paths(paths, cx);
            return;
        }
        let pane_focus = self.state.active_pane_focus();
        let mut indices: Vec<usize> = self
            .state
            .pane_view(pane_focus)
            .selected_indices
            .iter()
            .copied()
            .collect();
        indices.sort_unstable();

        let paths: Vec<std::path::PathBuf> = if indices.is_empty() {
            vec![
                self.state
                    .pane_view(pane_focus)
                    .primary_path
                    .as_path()
                    .to_path_buf(),
            ]
        } else {
            let items = &self.state.pane_view(pane_focus).items;
            indices
                .into_iter()
                .filter_map(|idx| items.get(idx).map(|it| it.path.as_path().to_path_buf()))
                .collect()
        };

        if !paths.is_empty() {
            self.open_properties_for_paths(paths, cx);
        }
    }

    /// Open Properties for a single `FilesPath` (e.g. a drive card info button on Home),
    /// delegating to `open_properties_for_paths`.
    pub fn open_properties_for_path(&mut self, path: FilesPath, cx: &mut Context<Self>) {
        self.open_properties_for_paths(vec![path.as_path().to_path_buf()], cx);
    }

    /// Open Properties for a specific list of file/folder paths, respecting the user's
    /// `use_classic_properties_dialog` preference and supporting both single and multi-item selection.
    pub fn open_properties_for_paths(
        &mut self,
        paths: Vec<std::path::PathBuf>,
        cx: &mut Context<Self>,
    ) {
        if paths.is_empty() {
            return;
        }
        let use_classic = self
            .state
            .settings
            .read(cx)
            .config()
            .preferences
            .use_classic_properties_dialog;

        if use_classic {
            #[cfg(windows)]
            {
                let files_paths: Vec<FilesPath> =
                    paths.iter().map(FilesPath::new).collect();
                let hwnd = self.state.window_hwnd;
                cx.background_executor()
                    .spawn(async move {
                        let _ = crate::platform::shell_service::ShellService::open_multi_properties_with_hwnd(
                            &files_paths,
                            Some(hwnd),
                        );
                    })
                    .detach();
                return;
            }
        }

        self.open_modern_properties_for_paths(paths, cx);
    }

    /// Mutable access to whichever modern Properties state is active (in-app modal or standalone window).
    pub fn properties_state_mut(
        &mut self,
    ) -> Option<&mut crate::ui::dialog_services::custom_properties_dialog::CustomPropertiesState>
    {
        if let Some(DialogType::CustomProperties { ref mut state }) = self.state.active_dialog {
            return Some(state.as_mut());
        }
        self.state.standalone_properties.as_deref_mut()
    }

    /// Save changes from the standalone Properties window; returns `true` on success so the caller can close the OS window.
    pub fn save_standalone_properties(&mut self, cx: &mut Context<Self>) -> bool {
        let res = self
            .state
            .standalone_properties
            .as_ref()
            .map(|s| s.apply_changes());
        if let Some(r) = res {
            if let Err(err_msg) = r {
                if let Some(ref mut s) = self.state.standalone_properties {
                    s.error = Some(err_msg);
                }
                cx.notify();
                return false;
            }
            self.state.standalone_properties = None;
            self.refresh(cx);
            cx.notify();
            return true;
        }
        true
    }

    /// Open the modern redesigned Files-community Properties dialog for one or more paths,
    /// spawning non-blocking background tasks for recursive folder size and streaming file hashes.
    pub fn open_modern_properties_for_paths(
        &mut self,
        paths: Vec<std::path::PathBuf>,
        cx: &mut Context<Self>,
    ) {
        use crate::ui::dialog_services::custom_properties_dialog::{
            CustomPropertiesState, build_details_sections_multi, build_details_sections_single,
            compute_file_hashes, compute_selection_sizes,
        };

        let open_separate = self
            .state
            .settings
            .read(cx)
            .config()
            .preferences
            .open_properties_in_separate_window;

        let mut prop_state = CustomPropertiesState::from_paths(paths.clone());

        if paths.len() == 1 && !prop_state.is_dir && !prop_state.is_drive {
            let fp = FilesPath::new(&prop_state.path);
            if let Ok(mut cache) = self.state.icon_cache.lock() {
                prop_state.thumbnail_path = cache.get(&fp).cloned();
            }
            if prop_state.thumbnail_path.is_none() {
                prop_state.thumbnail_path = self.state.thumbnail_cache.get(&fp);
            }
        }

        let need_size = prop_state.calculating_size;
        let need_hashes = prop_state.loading_hashes;
        let primary_path = prop_state.path.clone();

        if open_separate {
            self.state.standalone_properties = Some(Box::new(prop_state));
            let (mica_enabled, mica_alt, transparent_window, backdrop_material) = {
                let s = self.state.settings.read(cx);
                let app = &s.config().appearance;
                (
                    app.mica_enabled,
                    app.mica_alt,
                    app.transparent_window,
                    app.backdrop_material.clone(),
                )
            };
            let window_background = if transparent_window {
                WindowBackgroundAppearance::Transparent
            } else if mica_enabled && mica_alt {
                WindowBackgroundAppearance::MicaAltBackdrop
            } else if mica_enabled {
                WindowBackgroundAppearance::MicaBackdrop
            } else if backdrop_material.eq_ignore_ascii_case("acrylic") {
                WindowBackgroundAppearance::Blurred
            } else {
                WindowBackgroundAppearance::Opaque
            };
            let parent_view = cx.entity();
            cx.defer(move |cx| {
                let opts = WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                        None,
                        size(px(620.0), px(530.0)),
                        cx,
                    ))),
                    window_min_size: Some(size(px(520.0), px(420.0))),
                    titlebar: None,
                    window_background,
                    ..Default::default()
                };
                cx.open_window(opts, move |win, cx| {
                    win.set_window_title("Properties");
                    cx.new(|cx| {
                        crate::ui::components::dialogs_panels::PropertiesWindow::new(
                            parent_view,
                            cx,
                        )
                    })
                })
                .detach();
            });
        } else {
            let lock_path = std::path::PathBuf::from(&prop_state.path);
            let is_single_file = !prop_state.is_dir && prop_state.paths.len() <= 1;
            prop_state.show_ads = self
                .state
                .settings
                .read(cx)
                .config()
                .preferences
                .show_alternate_data_streams;
            self.state.active_dialog = Some(DialogType::CustomProperties {
                state: Box::new(prop_state),
            });
            if is_single_file {
                let weak_l = cx.weak_entity();
                let mut async_cx_l = cx.to_async();
                let bg_l = cx.background_executor().spawn(async move {
                    let fp = FilesPath::from(lock_path);
                    crate::core::file_lock_service::FileLockService::new()
                        .map(|s| s.get_locking_processes(&fp))
                        .unwrap_or_default()
                });
                cx.foreground_executor()
                    .spawn(async move {
                        let procs = bg_l.await;
                        let _ = weak_l.update(&mut async_cx_l, |this, cx| {
                            if let Some(DialogType::CustomProperties { ref mut state }) =
                                this.state.active_dialog
                            {
                                state.locking_processes = procs;
                                state.locks_loaded = true;
                                cx.notify();
                            }
                        });
                    })
                    .detach();
            }
            #[cfg(windows)]
            if let Some(DialogType::CustomProperties { ref state }) = self.state.active_dialog {
                let p_str = state.path.to_string_lossy();
                if p_str.len() <= 3 && p_str.as_bytes().get(1) == Some(&b':') {
                    let drv = p_str[..2].to_string();
                    let weak_w = cx.weak_entity();
                    let mut async_cx_w = cx.to_async();
                    let bg_w = cx.background_executor().spawn(async move {
                        crate::core::transfer::io_handle()
                            .block_on(crate::platform::windows::wmi_service::WmiService::get_drive_type(&drv))
                            .ok()
                    });
                    cx.foreground_executor()
                        .spawn(async move {
                            if let Some(dtype) = bg_w.await {
                                let _ = weak_w.update(&mut async_cx_w, |this, cx| {
                                    if let Some(DialogType::CustomProperties { ref mut state }) =
                                        this.state.active_dialog
                                        && !dtype.is_empty()
                                    {
                                        state.file_type = dtype;
                                        cx.notify();
                                    }
                                });
                            }
                        })
                        .detach();
                }
            }
        }
        cx.notify();

        if need_size {
            let paths_for_size = paths.clone();
            cx.spawn(async move |this, cx| {
                let (total_size, total_disk, files_count, folders_count) = cx
                    .background_executor()
                    .spawn(async move { compute_selection_sizes(&paths_for_size) })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    if let Some(state) = this.properties_state_mut()
                        && state.paths == paths
                    {
                        state.size = total_size;
                        state.size_on_disk = total_disk;
                        state.files_count = files_count;
                        state.folders_count = folders_count;
                        state.calculating_size = false;
                        state.details_sections = if state.is_multi() {
                            build_details_sections_multi(state)
                        } else {
                            build_details_sections_single(state)
                        };
                        cx.notify();
                    }
                });
            })
            .detach();
        }

        if need_hashes {
            let path_for_hash = primary_path.clone();
            cx.spawn(async move |this, cx| {
                let hashes_res = cx
                    .background_executor()
                    .spawn(async move { compute_file_hashes(&path_for_hash) })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    if let Some(state) = this.properties_state_mut()
                        && state.path == primary_path
                    {
                            match hashes_res {
                                Ok(hashes) => state.hashes = hashes,
                                Err(err) => state.error = Some(err),
                            }
                            state.loading_hashes = false;
                            cx.notify();
                        }
                });
            })
            .detach();
        }
    }

    /// Apply any pending edits in the modern Properties dialog (rename, attributes, shortcut,
    /// folder icon, compatibility flags) and close the dialog.
    pub fn save_and_close_properties_dialog(&mut self, cx: &mut Context<Self>) {
        let apply_res = if let Some(DialogType::CustomProperties { ref state }) =
            self.state.active_dialog
        {
            Some(state.apply_changes())
        } else {
            None
        };

        if let Some(res) = apply_res {
            if let Err(err_msg) = res {
                if let Some(DialogType::CustomProperties { ref mut state }) =
                    self.state.active_dialog
                {
                    state.error = Some(err_msg);
                    cx.notify();
                }
                return;
            }
            self.close_dialog(cx);
            self.refresh(cx);
        }
    }

    /// Switch from the modern Properties dialog directly to the classic Windows Properties dialog
    /// for the same single or multi-item selection.
    pub fn open_classic_properties_from_dialog(&mut self, cx: &mut Context<Self>) {
        let paths_opt = self.properties_state_mut().map(|s| s.paths.clone());

        if let Some(paths) = paths_opt {
            self.close_dialog(cx);
            #[cfg(windows)]
            {
                let files_paths: Vec<FilesPath> =
                    paths.iter().map(FilesPath::new).collect();
                let hwnd = self.state.window_hwnd;
                cx.background_executor()
                    .spawn(async move {
                        let _ = crate::platform::shell_service::ShellService::open_multi_properties_with_hwnd(
                            &files_paths,
                            Some(hwnd),
                        );
                    })
                    .detach();
            }
            #[cfg(not(windows))]
            {
                let _ = paths;
            }
        }
    }

    /// Dismiss the omnibar (path edit, search input focus/dropdown, or command palette).
    /// Returns true if the omnibar was active and was dismissed.
    pub fn dismiss_omnibar(&mut self, cx: &mut Context<Self>) -> bool {
        use crate::ui::components::navigation_bar::OmnibarMode;
        let was_active = self.state.nav_bar.edit_mode
            || self.state.nav_bar.show_suggestions
            || matches!(self.state.nav_bar.omnibar_mode, OmnibarMode::CommandPalette);
        // Do not clear active search results merely on window/view focus loss; explicit Escape / X
        // still calls `clear_search`. Yield typing focus (`edit_mode = false`) so the file list
        // regains keyboard navigation.
        if was_active {
            self.state.nav_bar.edit_mode = false;
            self.state.nav_bar.show_suggestions = false;
            self.state.nav_bar.selected_suggestion_index = None;
            self.state.nav_bar.ghost_prediction = None;
            if !matches!(self.state.nav_bar.omnibar_mode, OmnibarMode::Search) {
                self.state.nav_bar.exit_search_or_palette();
            }
            cx.notify();
        }
        was_active
    }

    pub fn save_session(&self, cx: &mut Context<Self>) {
        let nav = self.state.navigation.read(cx);
        let settings = self.state.settings.clone();

        let open_tabs: Vec<crate::config::config::TabSession> = nav
            .tabs
            .tabs
            .iter()
            .map(|t| crate::config::config::TabSession {
                path: t.path.to_string_lossy().into_owned(),
                view_mode: t.view_mode,
                zoom_level: t.zoom_level,
                secondary_pane_path: t
                    .secondary_pane_path
                    .as_ref()
                    .map(|p| p.to_string_lossy().into_owned()),
            })
            .collect();

        let active_index = nav.tabs.active_tab_index;
        let pane_layout_str = match nav.pane_layout {
            crate::core::navigation_manager::PaneLayout::Single => "single",
            crate::core::navigation_manager::PaneLayout::Horizontal => "horizontal",
            crate::core::navigation_manager::PaneLayout::Vertical => "vertical",
            crate::core::navigation_manager::PaneLayout::DualHorizontal => "horizontal",
            crate::core::navigation_manager::PaneLayout::DualVertical => "vertical",
        }
        .to_string();
        let active_pane_str = match nav.active_pane {
            crate::core::navigation_manager::PaneFocus::Primary => "primary",
            crate::core::navigation_manager::PaneFocus::Secondary => "secondary",
        }
        .to_string();

        static SESSION_CONFIG_SAVE_GEN: std::sync::atomic::AtomicU64 =
            std::sync::atomic::AtomicU64::new(0);
        let save_gen =
            SESSION_CONFIG_SAVE_GEN.fetch_add(1, std::sync::atomic::Ordering::AcqRel) + 1;
        let cfg_snapshot = settings.update(cx, move |s, _cx| {
            s.config.session.open_tabs = open_tabs;
            s.config.session.active_tab_index = active_index;
            s.config.session.pane_layout = pane_layout_str;
            s.config.session.active_pane = active_pane_str;
            s.config.clone()
        });
        cx.background_executor()
            .spawn(async move {
                if SESSION_CONFIG_SAVE_GEN.load(std::sync::atomic::Ordering::Acquire) == save_gen {
                    let _ = cfg_snapshot.save();
                }
            })
            .detach();
    }

    /// Update the active session path in memory and flush `session.json` off the UI thread.
    pub fn save_session_path(&mut self, cx: &mut Context<Self>) {
        static SESSION_PATH_SAVE_GEN: std::sync::atomic::AtomicU64 =
            std::sync::atomic::AtomicU64::new(0);
        let path = self.state.navigation.read(cx).active_pane_path();
        let (session_path, snapshot) = self
            .state
            .session_service
            .set_last_path_snapshot(path.to_string_lossy().as_ref());
        let save_gen =
            SESSION_PATH_SAVE_GEN.fetch_add(1, std::sync::atomic::Ordering::AcqRel) + 1;
        cx.background_executor()
            .spawn(async move {
                if SESSION_PATH_SAVE_GEN.load(std::sync::atomic::Ordering::Acquire) == save_gen {
                    crate::core::session_service::SessionService::save_snapshot(
                        &session_path,
                        &snapshot,
                    );
                }
            })
            .detach();
    }

    /// Open the documentation URL in the default browser.
    pub fn open_help(&self, _cx: &mut Context<Self>) {
        let url = "https://hermes-agent.nousresearch.com/docs";
        tracing::info!("Opening help URL: {}", url);
        #[cfg(windows)]
        {
            let url = url.to_string();
            std::thread::spawn(move || {
                use std::ffi::OsStr;
                use std::os::windows::ffi::OsStrExt;
                use windows::Win32::UI::Shell::ShellExecuteW;
                use windows::Win32::UI::WindowsAndMessaging::SW_SHOW;

                let _com = crate::platform::windows_interop::ComGuard::sta();
                let url_wide: Vec<u16> = OsStr::new(&url)
                    .encode_wide()
                    .chain(std::iter::once(0))
                    .collect();

                unsafe {
                    ShellExecuteW(
                        None,
                        windows::core::PCWSTR::null(),
                        windows::core::PCWSTR(url_wide.as_ptr()),
                        windows::core::PCWSTR::null(),
                        None,
                        SW_SHOW,
                    );
                }
            });
        }
        #[cfg(not(windows))]
        {
            let _ = std::process::Command::new("xdg-open")
                .arg(url)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();
        }
    }

    /// Restore the last session tabs and path from the session config.
    pub fn restore_last_session(&mut self, cx: &mut Context<Self>) {
        let config = self.state.settings.read(cx);
        let session = &config.config.session;
        let has_tabs = !session.open_tabs.is_empty();

        if has_tabs {
            let new_tabs: Vec<crate::core::navigation_manager::TabState> = session
                .open_tabs
                .iter()
                .map(|t| {
                    let path = crate::core::path_util::FilesPath::new(&t.path);
                    crate::core::navigation_manager::TabState::new_with_zoom(
                        path,
                        t.view_mode,
                        t.zoom_level,
                    )
                })
                .collect();

            let active_index = session
                .active_tab_index
                .min(new_tabs.len().saturating_sub(1));

            let pane_layout = match session.pane_layout.as_str() {
                "horizontal" => crate::core::navigation_manager::PaneLayout::Horizontal,
                "vertical" => crate::core::navigation_manager::PaneLayout::Vertical,
                _ => crate::core::navigation_manager::PaneLayout::Single,
            };
            let active_pane = match session.active_pane.as_str() {
                "secondary" => crate::core::navigation_manager::PaneFocus::Secondary,
                _ => crate::core::navigation_manager::PaneFocus::Primary,
            };

            self.state.navigation.update(cx, |nav, _cx| {
                nav.tabs.tabs = new_tabs;
                nav.tabs.active_tab_index = active_index;
                nav.tabs.closed_tabs.clear();
                nav.pane_layout = pane_layout;
                nav.active_pane = active_pane;
            });

            self.state.main_view.pane_type = match pane_layout {
                crate::core::navigation_manager::PaneLayout::Single => {
                    crate::ui::views::main_view::PaneType::Single
                }
                _ => crate::ui::views::main_view::PaneType::Dual,
            };

            let active_path = self
                .state
                .navigation
                .read(cx)
                .tabs
                .active_tab()
                .path
                .clone();
            self.navigate(active_path, cx);

            // Restore the zoom level from the active tab
            let restored_zoom = self.state.navigation.read(cx).tabs.active_tab().zoom_level;
            self.state.main_view.zoom_level = restored_zoom;
            self.load_tab_thumbnails(cx);
        } else {
            let last_path = self.state.session_service.last_path().to_string();
            if !last_path.is_empty() {
                tracing::info!("Restoring last session path: {}", last_path);
                let path = crate::core::path_util::FilesPath::new(&last_path);
                self.navigate(path, cx);
            } else {
                tracing::info!("No last session path to restore.");
            }
        }
    }

    pub fn open_in_secondary_pane(&mut self, path: FilesPath, cx: &mut Context<Self>) {
        let layout = self.state.navigation.read(cx).pane_layout;
        if layout == crate::core::navigation_manager::PaneLayout::Single {
            self.state.navigation.update(cx, |nav, _cx| {
                nav.split_pane_horizontal();
            });
        }
        self.state
            .navigation
            .update(cx, |nav, _cx| {
                nav.tabs.active_tab_mut().secondary_pane_path = Some(path);
            });
        let layout = self.state.navigation.read(cx).pane_layout;
        self.state.main_view.pane_type = match layout {
            crate::core::navigation_manager::PaneLayout::Single => {
                crate::ui::views::main_view::PaneType::Single
            }
            _ => crate::ui::views::main_view::PaneType::Dual,
        };
        if self.state.main_view.pane_type == crate::ui::views::main_view::PaneType::Dual {
            self.sync_secondary_pane_on_split(cx);
        }
        cx.notify();
    }

    /// Refresh the secondary pane (for split view)
    pub fn refresh_secondary_pane(&mut self, cx: &mut Context<Self>) {
        let secondary_path = self.state.secondary_view.primary_path.clone();
        if !secondary_path.as_path().as_os_str().is_empty() {
            self.state.remove_dir_snapshot(&secondary_path);
            self.navigate_pane(
                secondary_path,
                crate::core::navigation_manager::PaneFocus::Secondary,
                cx,
            );
        }
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let pane_focus = self.state.active_pane_focus();
        if matches!(
            self.state.pane_view(pane_focus).target,
            crate::ui::views::types::ViewTarget::Settings
        ) {
            self.refresh_drives_async(cx);
            cx.notify();
            return;
        }
        let path = self.state.pane_view(pane_focus).primary_path.clone();
        self.state.remove_dir_snapshot(&path);
        self.refresh_drives_async(cx);
        self.navigate_pane(path, pane_focus, cx);
    }

    /// Initialize a git repository in the current directory.
    pub fn git_init(&mut self, cx: &mut Context<Self>) -> anyhow::Result<()> {
        let path = self.state.main_view.primary_path.clone();
        git2::Repository::init(path.as_path())?;
        // Refresh git info in status bar
        self.state.status_bar.show_git_actions = GitService::is_repo(&path);
        self.state.status_bar.git_branch = GitService::get_branch(&path);
        cx.notify();
        Ok(())
    }

    /// Clone a git repository from the URL in the CloneRepo dialog
    pub fn git_clone(&mut self, cx: &mut Context<Self>) {
        // Check if there's an active CloneRepo dialog
        if let Some(DialogType::CloneRepo { ref mut state }) = self.state.active_dialog {
            // Validate inputs
            if let Err(e) = state.validate_url() {
                tracing::error!("Clone validation error: {}", e);
                return;
            }
            if let Err(e) = state.validate_destination() {
                tracing::error!("Clone validation error: {}", e);
                return;
            }

            let url = state.url.clone();
            let dest = state.destination_path.clone();
            let branch = state.branch.clone();
            let this_weak = cx.weak_entity();

            state.start_cloning();

            let mut async_cx = cx.to_async();
            cx.foreground_executor()
                .spawn(async move {
                    let result = async_cx
                        .background_executor()
                        .spawn(async move {
                            if let Some(ref branch_name) = branch {
                                let fo = git2::FetchOptions::new();
                                let mut builder = git2::build::RepoBuilder::new();
                                builder.fetch_options(fo);
                                builder.branch(branch_name)?;
                                builder.clone(&url, &dest)
                            } else {
                                git2::Repository::clone(&url, &dest)
                            }
                            .map(|_| dest)
                        })
                        .await;

                    this_weak
                        .update(&mut async_cx, |this, cx| {
                            match result {
                                Ok(cloned_dest) => {
                                    tracing::info!("Successfully cloned into {:?}", cloned_dest);
                                    if let Some(DialogType::CloneRepo { ref mut state }) =
                                        this.state.active_dialog
                                    {
                                        state.complete_cloning();
                                    }
                                    this.close_dialog(cx);
                                    let path = crate::core::path_util::FilesPath::from(cloned_dest);
                                    this.navigate(path, cx);
                                }
                                Err(e) => {
                                    tracing::error!("Failed to clone repository: {}", e);
                                    if let Some(DialogType::CloneRepo { ref mut state }) =
                                        this.state.active_dialog
                                    {
                                        state.is_cloning = false;
                                    }
                                    this.push_toast(
                                        format!("Git clone failed: {}", e),
                                        crate::ui::components::status_center::ToastSeverity::Warning,
                                        cx,
                                    );
                                    cx.notify();
                                }
                            }
                        })
                        .ok();
                })
                .detach();
        }
        cx.notify();
    }
    /// Terminate a locking process (`FileLockService::shutdown_process`) off-thread and refresh locks.
    pub fn end_locking_process(
        &mut self,
        pid: u32,
        path: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            let svc = crate::core::file_lock_service::FileLockService::new()?;
            svc.shutdown_process(pid)?;
            let fp = FilesPath::from(path);
            Ok::<_, String>(svc.get_locking_processes(&fp))
        });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    match res {
                        Ok(procs) => {
                            if let Some(DialogType::CustomProperties { ref mut state }) =
                                this.state.active_dialog
                            {
                                state.locking_processes = procs;
                                state.locks_loaded = true;
                            }
                            this.push_toast(
                                format!("Ended process PID {pid}"),
                                crate::ui::components::status_center::ToastSeverity::Success,
                                cx,
                            );
                        }
                        Err(err) => {
                            this.push_toast(
                                format!("Failed to end process PID {pid}: {err}"),
                                crate::ui::components::status_center::ToastSeverity::Warning,
                                cx,
                            );
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
    }

    /// Present an interactive transfer conflict prompt, or queue it if one is already visible.
    pub fn present_conflict_request(
        &mut self,
        req: crate::core::transfer::ConflictPromptRequest,
        cx: &mut Context<Self>,
    ) {
        if self.state.pending_conflict_reply.is_some()
            || matches!(self.state.active_dialog, Some(DialogType::Conflict { .. }))
        {
            self.state.queued_conflicts.push_back(req);
            return;
        }
        let info = req.info;
        let src_mod = crate::ui::views::helpers::format_system_time(
            std::fs::metadata(info.source_path.as_path())
                .ok()
                .and_then(|m| m.modified().ok()),
        );
        let dst_mod = crate::ui::views::helpers::format_system_time(
            std::fs::metadata(info.dest_path.as_path())
                .ok()
                .and_then(|m| m.modified().ok()),
        );
        let state = crate::ui::dialog_services::conflict_dialog::ConflictDialogState::new(
            info.source_path.to_string_lossy().into_owned(),
            info.dest_path.to_string_lossy().into_owned(),
            info.source_size.unwrap_or(0),
            info.dest_size.unwrap_or(0),
            src_mod,
            dst_mod,
        );
        self.state.pending_conflict_reply = Some(req.reply);
        self.state.active_dialog = Some(DialogType::Conflict {
            state: Box::new(state),
        });
        if self.state.window_hwnd != 0 {
            let service = crate::platform::taskbar_service::TaskbarProgressService::new();
            service.set_hwnd(self.state.window_hwnd);
            let _ = service.set_paused(50);
        }
        cx.notify();
    }

    /// Resolve the active interactive conflict dialog and show the next queued conflict if any.
    pub fn resolve_active_conflict(
        &mut self,
        res: crate::ui::dialog_services::conflict_dialog::ConflictResolution,
        cx: &mut Context<Self>,
    ) {
        use crate::ui::dialog_services::conflict_dialog::ConflictResolution;
        use files_core::conflict_resolution::Resolution;
        let apply_all = match self.state.active_dialog.as_ref() {
            Some(DialogType::Conflict { state }) => state.apply_to_all,
            _ => false,
        };
        let mapped = match res {
            ConflictResolution::Replace | ConflictResolution::ReplaceAll => Resolution::Replace,
            ConflictResolution::Skip | ConflictResolution::SkipAll => Resolution::Skip,
            ConflictResolution::Rename => Resolution::Rename,
        };
        let apply = apply_all || res.applies_to_all();
        if let Some(reply) = self.state.pending_conflict_reply.take() {
            let _ = reply.send((mapped, apply));
        }
        self.close_dialog(cx);
        if let Some(next) = self.state.queued_conflicts.pop_front() {
            self.present_conflict_request(next, cx);
        } else {
            self.sync_taskbar_progress();
        }
    }

    /// Cancel the active interactive conflict dialog (aborts remaining transfer items).
    pub fn cancel_active_conflict(&mut self, cx: &mut Context<Self>) {
        use files_core::conflict_resolution::Resolution;
        if let Some(reply) = self.state.pending_conflict_reply.take() {
            let _ = reply.send((Resolution::Cancel, true));
        }
        while let Some(queued) = self.state.queued_conflicts.pop_front() {
            let _ = queued.reply.send((Resolution::Cancel, true));
        }
        self.close_dialog(cx);
        self.sync_taskbar_progress();
    }

    /// Execute deletion of `paths` (`permanent = false` moves to Recycle Bin, `true` removes permanently).
    pub fn execute_delete_paths(
        &mut self,
        bufs: Vec<std::path::PathBuf>,
        permanent: bool,
        cx: &mut Context<Self>,
    ) {
        if bufs.is_empty() {
            return;
        }
        let use_trash = !permanent;
        let engine = self.state.progress_engine.clone();
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        cx.foreground_executor()
            .spawn(async move {
                use crate::core::progress::OpKind;
                use crate::core::transfer::{TransferOutcome, run_delete_job_recorded_rt};
                use crate::core::undo_redo::DeleteToTrashAction;
                let n = bufs.len();
                let label = if use_trash {
                    format!("Delete ({} items)", n)
                } else {
                    format!("Delete Permanently ({} items)", n)
                };
                let job = engine.start_job(label, OpKind::Delete).await;
                let parent_to_inv = bufs.first().and_then(|p| p.parent().map(|d| d.to_path_buf()));
                let failed_probe_paths = bufs.clone();
                let (outcome, trashed) =
                    run_delete_job_recorded_rt(engine.clone(), job, bufs, use_trash).await;
                let mut failure_msg: Option<String> = None;
                match outcome {
                    TransferOutcome::Done => {
                        engine.complete_job(job).await;
                    }
                    TransferOutcome::Cancelled => {
                        weak.update(&mut async_cx, |this, cx| {
                            this.state.status_center.update_job(
                                job,
                                crate::core::progress::OperationStatus::Cancelled,
                            );
                            cx.notify();
                        })
                        .ok();
                    }
                    TransferOutcome::Failed(reason) => {
                        let lockers = async_cx
                            .background_executor()
                            .spawn(async move {
                                let mut names = Vec::new();
                                if let Ok(svc) =
                                    crate::core::file_lock_service::FileLockService::new()
                                {
                                    for p in failed_probe_paths.iter().take(5) {
                                        for proc_info in svc.get_locking_processes(&FilesPath::from(p.clone())) {
                                            let entry = format!("{} (PID {})", proc_info.name, proc_info.pid);
                                            if !names.contains(&entry) {
                                                names.push(entry);
                                            }
                                        }
                                    }
                                }
                                names
                            })
                            .await;
                        let full = if lockers.is_empty() {
                            reason
                        } else {
                            format!("{reason} — Locked by: {}", lockers.join(", "))
                        };
                        failure_msg = Some(full.clone());
                        engine.fail_job(job, full).await;
                    }
                }
                if let Some(parent_dir) = parent_to_inv {
                    crate::storage::folder_size::refresh_changed_branch_background(parent_dir);
                }
                weak.update(&mut async_cx, |this, cx| {
                    if let Some(msg) = failure_msg {
                        this.push_toast(
                            format!("Delete failed: {msg}"),
                            crate::ui::components::status_center::ToastSeverity::Warning,
                            cx,
                        );
                    }
                    if use_trash && !trashed.is_empty() {
                        this.state
                            .undo_redo
                            .record_executed(Box::new(DeleteToTrashAction { paths: trashed }));
                    }
                    this.clear_selection(cx);
                    this.refresh(cx);
                })
                .ok();
            })
            .detach();
    }

    /// Delete selected items (honors `use_trash` and `delete_confirmation_policy`).
    pub fn delete_selected(&mut self, cx: &mut Context<Self>) {
        let du_paths: Option<Vec<std::path::PathBuf>> = match self.state.active_dialog.as_ref() {
            Some(crate::ui::components::dialogs::DialogType::ContextMenu {
                selected_paths,
                ..
            }) if matches!(
                self.state.main_view.target,
                crate::ui::views::types::ViewTarget::DiskUsage(_)
            ) && !selected_paths.is_empty() =>
            {
                Some(selected_paths.clone())
            }
            _ => None,
        };
        let bufs: Vec<std::path::PathBuf> = if let Some(p) = du_paths {
            p
        } else {
            let active_view = self.state.active_view();
            if active_view.selected_indices.is_empty() {
                return;
            }
            let items: Vec<_> = active_view
                .selected_indices
                .iter()
                .filter_map(|&i| active_view.items.get(i))
                .collect();
            if items.is_empty() {
                return;
            }
            items
                .iter()
                .map(|item| item.path.as_path().to_path_buf())
                .collect()
        };
        let (use_trash, policy) = {
            let prefs = &self.state.settings.read(cx).config().preferences;
            (prefs.use_trash, prefs.delete_confirmation_policy.clone())
        };
        let permanent = !use_trash;
        let confirm = policy == "always" || (policy == "permanent_only" && permanent);
        if confirm {
            self.state.active_dialog = Some(DialogType::ConfirmDelete {
                paths: bufs,
                permanent,
            });
            cx.notify();
        } else {
            self.execute_delete_paths(bufs, permanent, cx);
        }
    }

    /// Permanently delete selected items (bypasses recycle bin, honors `delete_confirmation_policy`).
    pub fn delete_permanently(&mut self, cx: &mut Context<Self>) {
        let active_view = self.state.active_view();
        if active_view.selected_indices.is_empty() {
            return;
        }
        let bufs: Vec<std::path::PathBuf> = active_view
            .selected_indices
            .iter()
            .filter_map(|&i| active_view.items.get(i))
            .map(|item| item.path.as_path().to_path_buf())
            .collect();
        if bufs.is_empty() {
            return;
        }
        let policy = self
            .state
            .settings
            .read(cx)
            .config()
            .preferences
            .delete_confirmation_policy
            .clone();
        if policy != "never" {
            self.state.active_dialog = Some(DialogType::ConfirmDelete {
                paths: bufs,
                permanent: true,
            });
            cx.notify();
        } else {
            self.execute_delete_paths(bufs, true, cx);
        }
    }

    pub fn start_edit_mode(&mut self, cx: &mut Context<Self>) {
        self.state.nav_bar.edit_mode = true;
        cx.notify();
    }

    /// Enter the navigation bar edit mode (alias for start_edit_mode)
    pub fn enter_edit_mode(&mut self, cx: &mut Context<Self>) {
        self.start_edit_mode(cx);
    }
    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.state.sidebar_visible = !self.state.sidebar_visible;
        self.sync_sidebar_config(cx);
        cx.notify();
    }

    /// Open a path in the preferred IDE (VS Code by default).
    /// Checks if a `.git` folder exists in the selected directory (or current dir if no selection).
    pub fn open_in_ide(&mut self, path: Option<FilesPath>, cx: &mut Context<Self>) {
        let dir_path = path
            .as_ref()
            .cloned()
            .unwrap_or_else(|| self.state.main_view.primary_path.clone());

        let project_path = dir_path.as_path().to_path_buf();

        // If the path is a file, use its parent directory
        let project_dir = if project_path.is_file() {
            project_path.parent().unwrap_or(&project_path).to_path_buf()
        } else {
            project_path.clone()
        };

        let has_git = project_dir.join(".git").exists();
        tracing::info!(
            "Open in IDE: {:?} (has_git: {}, is_dir: {})",
            project_dir,
            has_git,
            project_dir.is_dir()
        );

        #[cfg(windows)]
        {
            let service = crate::platform::open_in_ide_service::OpenInIDEService::new();
            let path_for_ide = project_dir.clone();
            cx.background_executor()
                .spawn(async move {
                    let _result = service.open_in_vscode(&path_for_ide).await;
                    tracing::info!("Open in IDE result: {:?}", _result);
                })
                .detach();
        }

        #[cfg(not(windows))]
        {
            let _ = project_dir;
            tracing::info!("Open in IDE not implemented on this platform");
        }

        cx.notify();
    }

    // ═══════════════════════════════════════════════════════════════
    // TERMINAL METHODS
    // ═══════════════════════════════════════════════════════════════

    /// Open a terminal at the specified path
    pub fn open_terminal_here(&mut self, path: &FilesPath, cx: &mut Context<Self>) {
        let terminal_type = {
            let settings = self.state.settings.read(cx);
            settings.config().terminal_app.clone()
        };

        if let Err(e) = crate::core::terminal_service::TerminalService::open_terminal(
            &terminal_type,
            path.as_path(),
        ) {
            tracing::error!("Failed to open terminal at {:?}: {}", path, e);
        }
    }

    /// Open a terminal as administrator at the specified path
    #[cfg(windows)]
    pub fn open_terminal_as_admin(&mut self, path: &FilesPath, cx: &mut Context<Self>) {
        use std::os::windows::process::CommandExt;
        use std::process::Command;

        let terminal_type = self.state.settings.read(cx).config().terminal_app.clone();
        let working_dir = if path.as_path().is_dir() {
            path.as_path().to_path_buf()
        } else if let Some(home) = dirs::home_dir() {
            home
        } else {
            std::path::PathBuf::from("C:\\")
        };

        let (exe, args) = crate::core::terminal_service::TerminalService::get_command(
            &terminal_type,
            &working_dir,
        );
        let ps_script = concat!(
            "if ($env:FILES_ADMIN_TERM_ARGS) { ",
            "Start-Process -FilePath $env:FILES_ADMIN_TERM_EXE -ArgumentList $env:FILES_ADMIN_TERM_ARGS -WorkingDirectory $env:FILES_ADMIN_TERM_DIR -Verb RunAs ",
            "} else { ",
            "Start-Process -FilePath $env:FILES_ADMIN_TERM_EXE -WorkingDirectory $env:FILES_ADMIN_TERM_DIR -Verb RunAs }"
        );

        let mut cmd = Command::new("powershell");
        cmd.args(["-NoProfile", "-Command", ps_script]);
        cmd.env("FILES_ADMIN_TERM_EXE", exe);
        cmd.env("FILES_ADMIN_TERM_ARGS", args.join(" "));
        cmd.env("FILES_ADMIN_TERM_DIR", working_dir.as_os_str());
        cmd.current_dir(&working_dir);
        cmd.creation_flags(0x00000010); // CREATE_NEW_CONSOLE
        cmd.stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        let _ = cmd.spawn();
    }

    #[cfg(not(windows))]
    pub fn open_terminal_as_admin(&mut self, _path: &FilesPath, _cx: &mut Context<Self>) {
        tracing::warn!("Open elevated terminal not implemented for this platform");
    }

    /// Open terminal at the current active pane path
    pub fn open_terminal_at_current(&mut self, cx: &mut Context<Self>) {
        let path = self.state.active_view().primary_path.clone();
        self.open_terminal_here(&path, cx);
    }

    pub fn close_dialog(&mut self, cx: &mut Context<Self>) {
        self.state.status_center.is_open = false;
        self.state.active_dialog = None;
        self.menu_tip = None;
        self.submenu_grace = None;
        self.submenu_intent = None;
        self.submenu_panel_hovered = false;
        self.submenu_row_hovered = false;
        cx.notify();
    }

    pub fn confirm_add_item(&mut self, cx: &mut Context<Self>) {
        if let Some(DialogType::AddItem { is_folder, input }) = self.state.active_dialog.clone() {
            let default_name = if is_folder { "New folder" } else { "New Text Document.txt" };
            let trimmed = input.text.trim();
            let final_name = if trimmed.is_empty() { default_name } else { trimmed };
            let mut target_path = self.state.active_view().primary_path.as_path().to_path_buf();
            target_path.push(final_name);
            let pane_focus = self.state.active_pane_focus();
            let current_path = self.state.pane_view(pane_focus).primary_path.clone();
            let action = crate::core::undo_redo::CreateItemAction {
                path: FilesPath::from(target_path),
                is_folder,
            };
            let weak = cx.weak_entity();
            let mut async_cx = cx.to_async();
            let bg = cx.background_executor().spawn(async move {
                use crate::core::undo_redo::UndoableAction;
                action.execute().map(|()| action)
            });
            cx.foreground_executor()
                .spawn(async move {
                    let res = bg.await;
                    let _ = weak.update(&mut async_cx, |this, cx| {
                        match res {
                            Ok(executed) => {
                                this.state.undo_redo.record_executed(Box::new(executed));
                                this.navigate_pane(current_path, pane_focus, cx);
                            }
                            Err(e) => {
                                tracing::warn!("Add item failed: {}", e);
                                this.push_toast(
                                    format!("Create item failed: {e}"),
                                    crate::ui::components::status_center::ToastSeverity::Warning,
                                    cx,
                                );
                            }
                        }
                    });
                })
                .detach();
        }
        self.state.active_dialog = None;
        cx.notify();
    }

    /// Open the "Connect to Remote Server / Bucket" modal dialog.
    pub fn open_connect_remote_dialog(&mut self, cx: &mut Context<Self>) {
        self.state.active_dialog = Some(DialogType::ConnectRemote {
            input: crate::ui::components::text_input::TextInputState::default(),
        });
        cx.notify();
    }

    /// Connect to a remote VFS / UNC URI entered in `DialogType::ConnectRemote`.
    pub fn confirm_connect_remote(&mut self, raw: String, pin: bool, cx: &mut Context<Self>) {
        let trimmed = raw.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        let fp = FilesPath::new(&trimmed);
        self.close_dialog(cx);
        if pin {
            self.pin_folder(fp.clone(), cx);
        }
        self.navigate(fp, cx);
    }

    pub fn open_zoom_slider(&mut self, position: gpui::Point<Pixels>, cx: &mut Context<Self>) {
        use crate::ui::components::dialogs::DialogType;
        if matches!(self.state.active_dialog, Some(DialogType::ZoomSlider { .. })) {
            self.close_dialog(cx);
            return;
        }
        // Reset any stale drag state from a previous incomplete drag
        self.zoom_drag_start = None;
        let current_zoom = self.state.main_view.zoom_level;
        let current_mode = self.state.main_view.view_mode;
        let is_locked = self.state.main_view.view_lock_enabled;
        self.state.active_dialog = Some(DialogType::ZoomSlider {
            position,
            current_zoom,
            current_mode,
            is_locked,
        });
        cx.notify();
    }

    pub fn zoom_in(&mut self, cx: &mut Context<Self>) {
        let next = (self.state.main_view.zoom_level + 0.1).min(1.0);
        self.set_zoom_level(next, cx);
    }

    pub fn zoom_out(&mut self, cx: &mut Context<Self>) {
        let next = (self.state.main_view.zoom_level - 0.1).max(0.0);
        self.set_zoom_level(next, cx);
    }

    pub fn reset_zoom(&mut self, cx: &mut Context<Self>) {
        let mode = self.state.main_view.view_mode;
        let next = crate::ui::views::helpers::zoom_for_view_mode(&mode);
        self.set_zoom_level(next, cx);
    }

    pub fn toggle_shelf(&mut self, cx: &mut Context<Self>) {
        self.state.main_view.shelf_visible = !self.state.main_view.shelf_visible;
        cx.notify();
    }

    pub fn end_zoom_drag(&mut self, _cx: &mut Context<Self>) {
        self.zoom_drag_start = None;
    }

    /// Coalesced async persistence for `AppConfig` so UI actions never block on disk I/O.
    pub fn save_config_async(&self, cx: &mut Context<Self>) {
        static CONFIG_SAVE_GEN: std::sync::atomic::AtomicU64 =
            std::sync::atomic::AtomicU64::new(0);
        let save_gen = CONFIG_SAVE_GEN.fetch_add(1, std::sync::atomic::Ordering::AcqRel) + 1;
        let cfg_snapshot = self.state.settings.read(cx).config.clone();
        cx.background_executor()
            .spawn(async move {
                if CONFIG_SAVE_GEN.load(std::sync::atomic::Ordering::Acquire) == save_gen {
                    let _ = cfg_snapshot.save();
                }
            })
            .detach();
    }

    /// Update zoom level immediately in memory (zero disk I/O) for smooth pinch/wheel gestures.
    pub fn set_zoom_level_live(&mut self, level: f32, cx: &mut Context<Self>) {
        let level = level.clamp(0.0, 1.0);
        self.state.main_view.zoom_level = level;
        self.state.secondary_view.zoom_level = level;

        // Keep dialog snapshots in sync so re-renders use live values
        if let Some(crate::ui::components::dialogs::DialogType::ZoomSlider {
            ref mut current_zoom,
            ..
        }) = self.state.active_dialog
        {
            *current_zoom = level;
        }

        // Persist zoom level on the active tab (per-view-mode)
        self.state.navigation.update(cx, |nav, _cx| {
            let tab = nav.tabs.active_tab_mut();
            tab.set_zoom_for_view(tab.view_mode, level);
        });

        cx.notify();
    }

    /// Persist the current zoom level to config and session asynchronously off the UI thread.
    pub fn commit_zoom_level(&mut self, cx: &mut Context<Self>) {
        let level = self.state.main_view.zoom_level.clamp(0.0, 1.0);
        let path = self.state.main_view.primary_path.clone();
        let view_mode = self.state.main_view.view_mode;
        let view_lock = self.state.main_view.view_lock_enabled;
        let settings = self.state.settings.clone();
        settings.update(cx, move |s, _cx| {
            // Always persist as the global "last used" zoom level
            s.config.view.last_zoom_level = level;

            // Save to per-directory preferences if lock is enabled
            if view_lock {
                let mut prefs = s.config.get_folder_preferences(&path);
                prefs.view_mode = view_mode;
                prefs.zoom_level = level;
                prefs.view_locked = true;
                s.config.set_folder_preferences(&path, prefs);
            }
        });
        self.save_config_async(cx);
        self.save_session(cx);
    }

    pub fn set_zoom_level(&mut self, level: f32, cx: &mut Context<Self>) {
        self.set_zoom_level_live(level, cx);
        self.commit_zoom_level(cx);
    }

    /// Handle native cross-platform trackpad pinch-to-zoom gestures (`PinchEvent`).
    pub fn handle_pinch_gesture(&mut self, event: &gpui::PinchEvent, cx: &mut Context<Self>) {
        if matches!(
            self.state.main_view.target,
            crate::ui::views::types::ViewTarget::Settings
                | crate::ui::views::types::ViewTarget::Home
        ) {
            return;
        }
        let dialog_blocks = self.state.active_dialog.as_ref().is_some_and(|d| {
            !matches!(
                d,
                crate::ui::components::dialogs::DialogType::ZoomSlider { .. }
            )
        });
        if dialog_blocks {
            return;
        }
        match event.phase {
            gpui::TouchPhase::Started => {
                self.state.trackpad_gesture.pinch_active = true;
            }
            gpui::TouchPhase::Moved => {
                if event.delta.abs() > 1e-4 {
                    let next = crate::app_state::TrackpadGestureState::compute_pinch_zoom(
                        self.state.active_view().zoom_level,
                        event.delta,
                    );
                    self.set_zoom_level_live(next, cx);
                }
            }
            gpui::TouchPhase::Ended | gpui::TouchPhase::Cancelled => {
                if self.state.trackpad_gesture.pinch_active {
                    self.state.trackpad_gesture.pinch_active = false;
                    self.commit_zoom_level(cx);
                }
            }
        }
    }

}

/// Returns `true` for file extensions that have per-file visual thumbnails (images, videos,
/// PDFs, Office docs, executables, shortcuts, etc.). Other extensions share a single cached
/// per-extension shell icon even when `show_thumbnails` is enabled, avoiding redundant COM calls.
pub fn is_thumbnail_eligible_ext(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png"
            | "jpg"
            | "jpeg"
            | "gif"
            | "webp"
            | "bmp"
            | "ico"
            | "cur"
            | "tiff"
            | "tif"
            | "tga"
            | "dds"
            | "hdr"
            | "heic"
            | "heif"
            | "avif"
            | "jxl"
            | "svg"
            | "raw"
            | "cr2"
            | "cr3"
            | "nef"
            | "arw"
            | "dng"
            | "orf"
            | "rw2"
            | "raf"
            | "pef"
            | "srw"
            | "psd"
            | "mp4"
            | "mkv"
            | "avi"
            | "mov"
            | "wmv"
            | "webm"
            | "m4v"
            | "flv"
            | "mpg"
            | "mpeg"
            | "ts"
            | "3gp"
            | "pdf"
            | "docx"
            | "xlsx"
            | "pptx"
            | "exe"
            | "lnk"
            | "url"
            | "msi"
            | "appx"
            | "msix"
            | "scr"
            | "cpl"
    )
}

#[cfg(test)]
mod icon_ext_tests {
    use super::is_thumbnail_eligible_ext;

    #[test]
    pub(super) fn test_is_thumbnail_eligible_ext() {
        assert!(is_thumbnail_eligible_ext("png"));
        assert!(is_thumbnail_eligible_ext("MP4"));
        assert!(is_thumbnail_eligible_ext("pdf"));
        assert!(is_thumbnail_eligible_ext("exe"));
        assert!(!is_thumbnail_eligible_ext("rs"));
        assert!(!is_thumbnail_eligible_ext("txt"));
        assert!(!is_thumbnail_eligible_ext("json"));
    }
}
