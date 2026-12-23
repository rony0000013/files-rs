use super::*;

type AppWatcher = files_core::debounced_file_watcher::DebouncedFileWatcher;

enum WatcherTask {
    Create {
        path: std::path::PathBuf,
        reply: tokio::sync::oneshot::Sender<
            Option<(
                AppWatcher,
                tokio::sync::mpsc::UnboundedReceiver<crate::storage::storage::FileEvent>,
            )>,
        >,
    },
    DropWatcher(AppWatcher),
}

fn watcher_worker_tx() -> &'static std::sync::mpsc::Sender<WatcherTask> {
    static TX: std::sync::OnceLock<std::sync::mpsc::Sender<WatcherTask>> =
        std::sync::OnceLock::new();
    TX.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<WatcherTask>();
        let _ = std::thread::Builder::new()
            .name("files-watcher-mgr".to_string())
            .spawn(move || {
                while let Ok(task) = rx.recv() {
                    match task {
                        WatcherTask::Create { path, reply } => {
                            let res = AppWindow::create_directory_watcher(&path);
                            let _ = reply.send(res);
                        }
                        WatcherTask::DropWatcher(w) => {
                            drop(w);
                        }
                    }
                }
            });
        tx
    })
}

impl AppWindow {
    // ---- Navigation Operations ----
    /// Start watching a folder for file system changes using `DebouncedFileWatcher` (50 ms coalescing).
    /// `secondary` determines if this is for the secondary pane (split view).
    pub(super) fn create_directory_watcher(
        watch_path: &std::path::Path,
    ) -> Option<(
        AppWatcher,
        tokio::sync::mpsc::UnboundedReceiver<crate::storage::storage::FileEvent>,
    )> {
        use notify::{event::ModifyKind, EventKind};
        use tokio::sync::mpsc;

        let handle = crate::core::transfer::io_handle();
        let (mut watcher, mut batch_rx) =
            AppWatcher::new_on_handle(handle.clone(), std::time::Duration::from_millis(50)).ok()?;
        if let Err(e) = watcher.watch(watch_path, false) {
            tracing::warn!("Failed to watch {:?}: {}", watch_path, e);
        }
        let (tx, rx) = mpsc::unbounded_channel();
        handle.spawn(async move {
            while let Some(batch) = batch_rx.recv().await {
                for event in batch {
                    let kind = match event.kind {
                        EventKind::Create(_) => event
                            .paths
                            .first()
                            .cloned()
                            .map(|p| crate::storage::storage::FileEvent::Created(FilesPath::new(p))),
                        EventKind::Modify(ModifyKind::Name(_)) => {
                            match (event.paths.first(), event.paths.get(1)) {
                                (Some(from), Some(to)) => {
                                    Some(crate::storage::storage::FileEvent::Renamed(
                                        FilesPath::new(from.clone()),
                                        FilesPath::new(to.clone()),
                                    ))
                                }
                                (Some(p), None) => Some(
                                    crate::storage::storage::FileEvent::Modified(FilesPath::new(p.clone())),
                                ),
                                _ => None,
                            }
                        }
                        EventKind::Modify(_) | EventKind::Any => event
                            .paths
                            .first()
                            .cloned()
                            .map(|p| crate::storage::storage::FileEvent::Modified(FilesPath::new(p))),
                        EventKind::Remove(_) => event
                            .paths
                            .first()
                            .cloned()
                            .map(|p| crate::storage::storage::FileEvent::Removed(FilesPath::new(p))),
                        _ => None,
                    };
                    if let Some(e) = kind
                        && tx.send(e).is_err()
                    {
                        return;
                    }
                }
            }
        });
        Some((watcher, rx))
    }

    pub fn start_file_watcher_for(&mut self, path: FilesPath, secondary: bool) {
        if let Some((w, rx)) = Self::create_directory_watcher(path.as_path()) {
            if secondary {
                self.file_watcher_secondary = Some(w);
                self.file_event_rx_secondary = Some(rx);
            } else {
                self.file_watcher = Some(w);
                self.file_event_rx = Some(rx);
            }
        }
    }

    /// Start watching a folder on the persistent watcher worker thread so `notify`'s synchronous
    /// watch setup (and `CreateThread`) never stalls tab or folder navigation or starves GPUI's background executor.
    pub fn start_file_watcher_async(
        &mut self,
        path: FilesPath,
        secondary: bool,
        cancel_token: crate::core::perf::cancellable_load::CancellationToken,
        cx: &mut Context<Self>,
    ) {
        self.stop_file_watcher(secondary);
        let watch_path = path.as_path().to_path_buf();
        let (tx, rx_watch) = tokio::sync::oneshot::channel();
        let _ = watcher_worker_tx().send(WatcherTask::Create {
            path: watch_path,
            reply: tx,
        });
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        cx.foreground_executor()
            .spawn(async move {
                let Ok(Some((w, rx))) = rx_watch.await else {
                    return;
                };
                if cancel_token.is_cancelled() {
                    let _ = watcher_worker_tx().send(WatcherTask::DropWatcher(w));
                    return;
                }
                let _ = weak.update(&mut async_cx, |this, _cx| {
                    let current_matches = if secondary {
                        this.state.secondary_view.primary_path == path
                    } else {
                        this.state.main_view.primary_path == path
                    };
                    if !current_matches || cancel_token.is_cancelled() {
                        let _ = watcher_worker_tx().send(WatcherTask::DropWatcher(w));
                        return;
                    }
                    if secondary {
                        if let Some(old) = this.file_watcher_secondary.replace(w) {
                            let _ = watcher_worker_tx().send(WatcherTask::DropWatcher(old));
                        }
                        this.file_event_rx_secondary = Some(rx);
                    } else {
                        if let Some(old) = this.file_watcher.replace(w) {
                            let _ = watcher_worker_tx().send(WatcherTask::DropWatcher(old));
                        }
                        this.file_event_rx = Some(rx);
                    }
                });
            })
            .detach();
    }

    /// Start watching primary folder
    pub fn start_file_watcher(&mut self, path: FilesPath) {
        self.stop_file_watcher(false);
        self.start_file_watcher_for(path, false);
    }

    /// Start watching secondary folder (split view)
    pub fn start_file_watcher_secondary(&mut self, path: FilesPath) {
        self.stop_file_watcher(true);
        self.start_file_watcher_for(path, true);
    }

    /// Stop file watcher. `secondary` determines which watcher to stop.
    /// Hands the OS watcher to the persistent worker thread so dropping it never blocks the UI thread
    /// and never calls `CreateThread` on tab switch.
    pub fn stop_file_watcher(&mut self, secondary: bool) {
        if secondary {
            if let Some(w) = self.file_watcher_secondary.take() {
                let _ = watcher_worker_tx().send(WatcherTask::DropWatcher(w));
            }
            self.file_event_rx_secondary = None;
        } else {
            if let Some(w) = self.file_watcher.take() {
                let _ = watcher_worker_tx().send(WatcherTask::DropWatcher(w));
            }
            self.file_event_rx = None;
        }
    }

    /// Stop all file watchers
    pub fn stop_all_file_watchers(&mut self) {
        self.stop_file_watcher(false);
        self.stop_file_watcher(true);
    }

    /// Poll for file system events, incrementally invalidate changed folder-size cache branches
    /// in a single coalesced background task, and trigger a debounced directory reload.
    pub fn poll_file_events(&mut self, cx: &mut Context<Self>) {
        let mut changed_paths: std::collections::HashSet<std::path::PathBuf> =
            std::collections::HashSet::new();
        let mut refresh_primary = false;
        if let Some(rx) = &mut self.file_event_rx {
            while let Ok(event) = rx.try_recv() {
                if changed_paths.len() < 64 {
                    match event {
                        crate::storage::storage::FileEvent::Created(p)
                        | crate::storage::storage::FileEvent::Modified(p)
                        | crate::storage::storage::FileEvent::Removed(p) => {
                            let pb = p.as_path().to_path_buf();
                            changed_paths.insert(pb.parent().map(|par| par.to_path_buf()).unwrap_or(pb));
                        }
                        crate::storage::storage::FileEvent::Renamed(from, to) => {
                            let fb = from.as_path().to_path_buf();
                            let tb = to.as_path().to_path_buf();
                            changed_paths.insert(fb.parent().map(|par| par.to_path_buf()).unwrap_or(fb));
                            changed_paths.insert(tb.parent().map(|par| par.to_path_buf()).unwrap_or(tb));
                        }
                    }
                }
                refresh_primary = true;
            }
        }

        let mut refresh_secondary = false;
        if let Some(rx) = &mut self.file_event_rx_secondary {
            while let Ok(event) = rx.try_recv() {
                if changed_paths.len() < 64 {
                    match event {
                        crate::storage::storage::FileEvent::Created(p)
                        | crate::storage::storage::FileEvent::Modified(p)
                        | crate::storage::storage::FileEvent::Removed(p) => {
                            let pb = p.as_path().to_path_buf();
                            changed_paths.insert(pb.parent().map(|par| par.to_path_buf()).unwrap_or(pb));
                        }
                        crate::storage::storage::FileEvent::Renamed(from, to) => {
                            let fb = from.as_path().to_path_buf();
                            let tb = to.as_path().to_path_buf();
                            changed_paths.insert(fb.parent().map(|par| par.to_path_buf()).unwrap_or(fb));
                            changed_paths.insert(tb.parent().map(|par| par.to_path_buf()).unwrap_or(tb));
                        }
                    }
                }
                refresh_secondary = true;
            }
        }

        if !changed_paths.is_empty() {
            std::thread::spawn(move || {
                for p in changed_paths {
                    crate::storage::folder_size::invalidate_path_and_ancestors(&p);
                    if p.is_dir() {
                        crate::storage::folder_size::compute_and_store(&p);
                    }
                }
            });
        }

        if !refresh_primary && !refresh_secondary {
            return;
        }

        let now = std::time::Instant::now();
        if let Some(last) = self.last_watcher_refresh
            && now.duration_since(last) < std::time::Duration::from_millis(750)
        {
            return;
        }
        self.last_watcher_refresh = Some(now);

        if refresh_primary {
            let p = self.state.main_view.primary_path.clone();
            if !p.as_path().as_os_str().is_empty()
                && !matches!(
                    self.state.main_view.target,
                    crate::ui::views::types::ViewTarget::Home
                        | crate::ui::views::types::ViewTarget::RecycleBin
                        | crate::ui::views::types::ViewTarget::Settings
                )
            {
                // Keep the stale snapshot on screen while the background reload runs.
                // Popping it here forces a cold re-enumeration on every watcher event â€”
                // on a spun-down USB HDD that is exactly the multi-second tab-switch stall.
                self.navigate_pane(p, crate::core::navigation_manager::PaneFocus::Primary, cx);
            }
        }
        if refresh_secondary {
            let p = self.state.secondary_view.primary_path.clone();
            if !p.as_path().as_os_str().is_empty() {
                self.navigate_pane(
                    p,
                    crate::core::navigation_manager::PaneFocus::Secondary,
                    cx,
                );
            }
        }
    }

    /// Prepare viewport-bounded FLIP reflow offsets for primary & secondary panes
    /// whenever target content width or zoom changes.
    /// Returns `true` if any reflow animation is currently active.
    pub fn prepare_pane_reflows(&mut self) -> bool {
        let content_w = self
            .state
            .pane_layout_content_width(f32::from(self.state.last_window_size.width));

        match self.state.main_view.pane_type {
            crate::ui::views::main_view::PaneType::Single => {
                self.state.main_view.prepare_reflow_for_pane(content_w);
            }
            crate::ui::views::main_view::PaneType::Dual => {
                let is_horiz = matches!(
                    self.state.main_view.dual_pane_split,
                    crate::ui::views::types::DualPaneSplit::Horizontal
                );
                let ratio = self.state.main_view.dual_pane_ratio.clamp(0.2, 0.8);
                let primary_w = if is_horiz {
                    ((content_w - 6.0) * ratio).max(160.0)
                } else {
                    content_w
                };
                let secondary_w = if is_horiz {
                    (content_w - 6.0 - primary_w).max(160.0)
                } else {
                    content_w
                };
                self.state.main_view.prepare_reflow_for_pane(primary_w);
                self.state.secondary_view.prepare_reflow_for_pane(secondary_w);
            }
        }

        self.state.main_view.reflow_anim.active || self.state.secondary_view.reflow_anim.active
    }

    /// Called at the start of render(). Ticks active bouncy scroll physics and UI animations
    /// and pushes offsets to scroll handles. Next-frame scheduling is handled once in `render()`.
    pub fn tick_bouncy_scrolls(&mut self, _window: &Window, cx: &mut Context<Self>) -> bool {
        // Compute frame-time delta for frame-rate-independent physics
        let dt = if let Some(last) = self.last_render_time {
            let elapsed = std::time::Instant::now()
                .duration_since(last)
                .as_secs_f64() as f32;
            elapsed.clamp(1.0 / 240.0, 1.0 / 15.0)
        } else {
            1.0 / 60.0
        };
        self.last_render_time = Some(std::time::Instant::now());

        // Poll OS cursor & left button when dragging a tab so cross-window docking and
        // desktop drag-out work seamlessly even when the cursor leaves this window!
        let mut os_drag_active = false;
        if self.state.tab_drag.is_dragging
            && let Some(((local_x, local_y), (screen_x, screen_y), lbutton_down)) =
                crate::ui::components::tab_interactions::query_os_cursor_and_lbutton(
                    self.state.window_hwnd,
                    self.state.last_scale_factor,
                )
            {
                self.state.tab_drag.screen_x = screen_x;
                self.state.tab_drag.screen_y = screen_y;
                let win_w = f32::from(self.state.last_window_size.width).max(800.0);
                if !lbutton_down {
                    // User released the mouse button (possibly outside the window or over another window)
                    self.end_tab_drag(None, cx);
                } else {
                    if (local_x - self.state.tab_drag.current_x).abs() > 0.5
                        || (local_y - self.state.tab_drag.current_y).abs() > 0.5
                    {
                        self.update_tab_drag_with_width(local_x, local_y, win_w, cx);
                    }
                    os_drag_active = true;
                }
            }

        let tab_anim_tick = self.state.tab_drag.tick_animations(dt);
        let nav_anim_tick = self
            .state
            .nav_bar
            .tick_animations(dt, self.state.main_view.search_state.loading);
        let status_anim_tick = self.state.status_center.tick_animations(dt);
        let mut drag_anim_tick = false;
        if self.state.main_view.drag_state.is_dragging
            && self.state.main_view.drag_state.anim_progress < 1.0
        {
            if self.state.main_view.drag_state.anim_progress == 0.0 {
                self.state.main_view.drag_state.anim_progress = 0.01;
            } else {
                self.state.main_view.drag_state.anim_progress =
                    (self.state.main_view.drag_state.anim_progress + dt / 0.12).min(1.0);
            }
            drag_anim_tick = true;
        }

        // Detect newly opened dialogs/menus and toolbar ribbon flyouts to drive cohesive Fluent entrance animations
        let cur_dialog_disc = self.state.active_dialog.as_ref().map(std::mem::discriminant);
        let cur_ctx_gen = self.state.context_menu_gen;
        let cur_flyout = self
            .state
            .main_view
            .toolbar_customization
            .active_flyout
            .clone();
        if (cur_dialog_disc.is_some()
            && (cur_dialog_disc != self.prev_dialog_disc || cur_ctx_gen != self.prev_context_menu_gen))
            || (cur_flyout.is_some() && cur_flyout != self.prev_active_flyout)
        {
            self.state.overlay_entrance_progress = 0.0;
        }
        self.prev_dialog_disc = cur_dialog_disc;
        self.prev_context_menu_gen = cur_ctx_gen;
        self.prev_active_flyout = cur_flyout;

        let is_ctx_menu = matches!(
            self.state.active_dialog,
            Some(DialogType::ContextMenu { .. })
        );
        let overlay_dur = if is_ctx_menu { 0.095 } else { 0.13 };
        let mut overlay_anim_tick = false;
        if (self.state.active_dialog.is_some()
            || self
                .state
                .main_view
                .toolbar_customization
                .active_flyout
                .is_some())
            && self.state.overlay_entrance_progress < 1.0
        {
            if self.state.overlay_entrance_progress == 0.0 {
                self.state.overlay_entrance_progress = 0.01;
            } else {
                self.state.overlay_entrance_progress =
                    (self.state.overlay_entrance_progress + dt / overlay_dur).min(1.0);
            }
            overlay_anim_tick = true;
        }

        let cur_sub = match &self.state.active_dialog {
            Some(DialogType::ContextMenu { open_submenu, .. }) => *open_submenu,
            _ => None,
        };
        if cur_sub.is_some() && cur_sub != self.prev_submenu_kind {
            self.state.submenu_entrance_progress = 0.0;
        }
        self.prev_submenu_kind = cur_sub;
        if cur_sub.is_some() && self.state.submenu_entrance_progress < 1.0 {
            if self.state.submenu_entrance_progress == 0.0 {
                self.state.submenu_entrance_progress = 0.01;
            } else {
                self.state.submenu_entrance_progress =
                    (self.state.submenu_entrance_progress + dt / 0.085).min(1.0);
            }
            overlay_anim_tick = true;
        }

        let mut nav_entrance_tick = false;
        for pv in [&mut self.state.main_view, &mut self.state.secondary_view] {
            if pv.nav_entrance_progress < 1.0 {
                if pv.nav_entrance_progress == 0.0 {
                    pv.nav_entrance_progress = 0.01;
                } else {
                    pv.nav_entrance_progress = (pv.nav_entrance_progress + dt / 0.15).min(1.0);
                }
                nav_entrance_tick = true;
            }
        }

        let mut sidebar_width_tick = false;
        if let Some(start) = self.state.sidebar.anim_start_time {
            if start.elapsed() < std::time::Duration::from_millis(205) {
                sidebar_width_tick = true;
            } else {
                self.state.sidebar.anim_start_time = None;
                sidebar_width_tick = true;
            }
        }

        let mut side_pane_width_tick = false;
        {
            let target_sp_w = if self.state.main_view.side_pane
                != crate::ui::views::main_view::SidePaneMode::None
                && !matches!(
                    self.state.main_view.target,
                    crate::ui::views::types::ViewTarget::Settings
                ) {
                self.state.main_view.side_pane_width.unwrap_or(300.0)
            } else {
                0.0
            };
            if self.state.main_view.side_pane_resize_start_x.is_some() {
                self.state.main_view.side_pane_anim_width = target_sp_w;
            } else {
                let diff = target_sp_w - self.state.main_view.side_pane_anim_width;
                if diff.abs() > 0.5 {
                    if self.state.main_view.side_pane_anim_width == 0.0 && target_sp_w > 0.0 {
                        self.state.main_view.side_pane_anim_width = 12.0;
                    } else {
                        let alpha = 1.0 - (-18.0 * dt).exp();
                        self.state.main_view.side_pane_anim_width += diff * alpha;
                    }
                    side_pane_width_tick = true;
                } else if diff.abs() > 0.0 {
                    self.state.main_view.side_pane_anim_width = target_sp_w;
                    side_pane_width_tick = true;
                }
            }
        }

        // Prepare FLIP reflow animations after updating pane dimensions so offsets match
        // the exact same-frame layout width used by MainView::build_with_secondary.
        self.prepare_pane_reflows();
        let reflow_main_tick = self.state.main_view.reflow_anim.tick(dt);
        let reflow_sec_tick = self.state.secondary_view.reflow_anim.tick(dt);
        let reflow_anim_tick = reflow_main_tick || reflow_sec_tick;

        // Edge auto-scroll when dragging files or marquee-selecting near the top/bottom viewport edge
        let mut edge_scroll_tick = false;
        {
            use crate::core::navigation_manager::PaneFocus;
            use crate::ui::components::bouncy_scroll::{
                compute_edge_scroll_velocity, uniformlist_scroll_info,
            };

            let win_w = f32::from(self.state.last_window_size.width).max(400.0);
            let win_h = f32::from(self.state.last_window_size.height).max(300.0);
            let sidebar_w = if self.state.sidebar_visible {
                self.state.sidebar.get_display_width()
            } else {
                0.0
            };
            let side_pane_w = if self.state.main_view.side_pane
                != crate::ui::views::main_view::SidePaneMode::None
                && !matches!(
                    self.state.main_view.target,
                    crate::ui::views::types::ViewTarget::Settings
                )
            {
                self.state.main_view.side_pane_width.unwrap_or(300.0) + 6.0
            } else {
                0.0
            };
            let content_w = (win_w - sidebar_w - side_pane_w - 16.0).max(200.0);

            let active_lasso_pane = if self.state.main_view.is_lasso_active() {
                Some(PaneFocus::Primary)
            } else if self.state.secondary_view.is_lasso_active() {
                Some(PaneFocus::Secondary)
            } else {
                None
            };

            let auto_scroll_target: Option<(PaneFocus, f32, f32, f32, bool)> =
                if let Some(lasso_pane) = active_lasso_pane {
                    self.state
                        .pane_view(lasso_pane)
                        .lasso_state
                        .as_ref()
                        .map(|lasso| {
                            let wx = lasso.pane_origin.x + lasso.current.x;
                            let wy = lasso.pane_origin.y + lasso.current.y;
                            let top = lasso.pane_origin.y.max(120.0);
                            (lasso_pane, wx, wy, top, true)
                        })
                } else if self.state.main_view.drag_state.is_dragging
                    && !self.state.main_view.drag_state.os_drag_dispatched
                {
                    let cur = self.state.main_view.drag_state.current;
                    let pane_focus = if self.state.main_view.pane_type
                        == crate::ui::views::main_view::PaneType::Dual
                    {
                        match self.state.main_view.dual_pane_split {
                            crate::ui::views::types::DualPaneSplit::Horizontal => {
                                let primary_w =
                                    (content_w - 6.0) * self.state.main_view.dual_pane_ratio;
                                if cur.x > sidebar_w + primary_w + 6.0 {
                                    PaneFocus::Secondary
                                } else {
                                    PaneFocus::Primary
                                }
                            }
                            crate::ui::views::types::DualPaneSplit::Vertical => {
                                let mid_y = 128.0 + (win_h - 168.0) * self.state.main_view.dual_pane_ratio;
                                if cur.y > mid_y {
                                    PaneFocus::Secondary
                                } else {
                                    PaneFocus::Primary
                                }
                            }
                        }
                    } else {
                        PaneFocus::Primary
                    };
                    Some((pane_focus, cur.x, cur.y, 128.0, false))
                } else {
                    None
                };

            if let Some((pane_focus, wx, wy, list_top, is_lasso)) = auto_scroll_target {
                let list_bottom = (win_h - 38.0).max(list_top + 80.0);
                let vel = compute_edge_scroll_velocity(wy, list_top, list_bottom, 68.0);
                if vel.abs() > 0.1 {
                    let pane_w = if self.state.main_view.pane_type
                        == crate::ui::views::main_view::PaneType::Dual
                        && matches!(
                            self.state.main_view.dual_pane_split,
                            crate::ui::views::types::DualPaneSplit::Horizontal
                        ) {
                        let r = self.state.main_view.dual_pane_ratio.clamp(0.2, 0.8);
                        if pane_focus == PaneFocus::Primary {
                            ((content_w - 6.0) * r).max(160.0)
                        } else {
                            (content_w - 6.0 - ((content_w - 6.0) * r).max(160.0)).max(160.0)
                        }
                    } else {
                        content_w
                    };

                    let (curr_y, raw_max_y, handle_vp_h, content_h) = {
                        let pv = self.state.pane_view(pane_focus);
                        uniformlist_scroll_info(&pv.uniform_list_scroll_handle)
                    };
                    let fallback_vp_h = (list_bottom - list_top).max(80.0);
                    let effective_vp_h = if handle_vp_h > 1.0 && (handle_vp_h - content_h).abs() > 1.0
                    {
                        handle_vp_h
                    } else {
                        handle_vp_h.max(fallback_vp_h)
                    };
                    let max_y = (content_h - effective_vp_h).max(0.0).max(
                        if content_h > effective_vp_h + 1.0 {
                            raw_max_y
                        } else {
                            0.0
                        },
                    );
                    if max_y > 1.0 {
                        let base_off = {
                            let pv = self.state.pane_view(pane_focus);
                            if pv.bouncy_scroll.offset == 0.0 && curr_y.abs() > 0.5 {
                                curr_y
                            } else {
                                pv.bouncy_scroll.offset
                            }
                        };
                        let next_off = (base_off + vel * dt).clamp(-max_y, 0.0);
                        if (next_off - base_off).abs() > 0.05 {
                            let selection_changed = {
                                let pv = self.state.pane_view_mut(pane_focus);
                                pv.bouncy_scroll.viewport_height = effective_vp_h;
                                pv.bouncy_scroll.content_height = content_h;
                                pv.bouncy_scroll.max_offset = -max_y;
                                pv.bouncy_scroll.set_immediate_offset(next_off);
                                pv.uniform_list_scroll_handle
                                    .0
                                    .borrow()
                                    .base_handle
                                    .set_offset(gpui::point(px(0.0), px(next_off)));
                                if is_lasso {
                                    let eff_w = pv
                                        .lasso_state
                                        .as_ref()
                                        .map(|l| l.pane_width)
                                        .filter(|&w| w > 50.0)
                                        .unwrap_or(pane_w);
                                    pv.lasso_update_at_window_pos(gpui::point(wx, wy), eff_w)
                                } else {
                                    false
                                }
                            };
                            if selection_changed {
                                self.sync_pane_selection_model_during_lasso(pane_focus, cx);
                            }
                            edge_scroll_tick = true;
                        }
                    }
                }
            }
        }

        let sidebar_tick;
        let main_tick;
        let secondary_tick;
        let side_pane_tick;
        let peek_tick;
        {
            let bs = &mut self.state.sidebar.bouncy_scroll;
            bs.post_settle_cooldown = bs.post_settle_cooldown.saturating_sub(1);
            sidebar_tick = if bs.animating {
                bs.tick_spring(dt)
            } else {
                false
            };
        }
        {
            let bs = &mut self.state.main_view.bouncy_scroll;
            bs.post_settle_cooldown = bs.post_settle_cooldown.saturating_sub(1);
            main_tick = if bs.animating {
                bs.tick_spring(dt)
            } else {
                false
            };
        }
        {
            let bs = &mut self.state.secondary_view.bouncy_scroll;
            bs.post_settle_cooldown = bs.post_settle_cooldown.saturating_sub(1);
            secondary_tick = if bs.animating {
                bs.tick_spring(dt)
            } else {
                false
            };
        }
        {
            let bs = &mut self.state.main_view.side_pane_bouncy_scroll;
            bs.post_settle_cooldown = bs.post_settle_cooldown.saturating_sub(1);
            side_pane_tick = if bs.animating {
                bs.tick_spring(dt)
            } else {
                false
            };
        }
        {
            let bs = &mut self.state.main_view.peek_bouncy_scroll;
            bs.post_settle_cooldown = bs.post_settle_cooldown.saturating_sub(1);
            peek_tick = if bs.animating {
                bs.tick_spring(dt)
            } else {
                false
            };
        }
        let mut video_tick = false;
        // Real player drives the timeline when present; otherwise simulate.
        if let Some(player) = self.state.video_player.as_ref().filter(|_| {
            matches!(
                self.state.main_view.preview_content,
                crate::ui::views::main_view::PreviewContent::Video(_)
            )
        }) {
            let dur = player.duration_secs().max(0.1);
            let pos = player.progress_secs().clamp(0.0, dur);
            self.state.main_view.video_progress = (pos / dur) as f32;
            if player.has_ended() {
                self.state.main_view.video_playing = false;
            } else {
                self.state.main_view.video_playing = player.is_playing();
            }
            let prev_frame_ts = self.state.main_view.video_frame.as_ref().map(|f| f.pts_secs);
            self.state.main_view.video_frame = player.current_frame();
            let frame_changed =
                self.state.main_view.video_frame.as_ref().map(|f| f.pts_secs) != prev_frame_ts;
            video_tick = self.state.main_view.video_playing || frame_changed;
        } else if self.state.main_view.video_playing {
            let dur = match &self.state.main_view.preview_content {
                crate::ui::views::main_view::PreviewContent::Video(info)
                | crate::ui::views::main_view::PreviewContent::Audio(info) => {
                    info.duration_secs.unwrap_or(30.0).max(5.0) as f32
                }
                _ => 30.0,
            };
            self.state.main_view.video_progress += dt / dur;
            if self.state.main_view.video_progress >= 1.0 {
                self.state.main_view.video_progress = 0.0;
                self.state.main_view.video_playing = false;
            }
            video_tick = true;
        }

        let main_settled = !self.state.main_view.bouncy_scroll.animating
            && self.state.main_view.bouncy_scroll.post_settle_cooldown == 4;
        let secondary_settled = !self.state.secondary_view.bouncy_scroll.animating
            && self.state.secondary_view.bouncy_scroll.post_settle_cooldown == 4;
        let side_pane_settled = !self.state.main_view.side_pane_bouncy_scroll.animating
            && self.state.main_view.side_pane_bouncy_scroll.post_settle_cooldown == 4;
        let peek_settled = !self.state.main_view.peek_bouncy_scroll.animating
            && self.state.main_view.peek_bouncy_scroll.post_settle_cooldown == 4;

        if sidebar_tick
            || main_tick
            || main_settled
            || secondary_tick
            || secondary_settled
            || side_pane_tick
            || side_pane_settled
            || peek_tick
            || peek_settled
            || video_tick
            || tab_anim_tick
            || nav_anim_tick
            || status_anim_tick
            || drag_anim_tick
            || overlay_anim_tick
            || nav_entrance_tick
            || sidebar_width_tick
            || side_pane_width_tick
            || reflow_anim_tick
            || edge_scroll_tick
            || os_drag_active
        {
            if main_tick || main_settled {
                let offset = self.state.main_view.bouncy_scroll.offset;
                if matches!(
                    self.state.main_view.target,
                    crate::ui::views::main_view::ViewTarget::Home
                        | crate::ui::views::main_view::ViewTarget::Settings
                        | crate::ui::views::main_view::ViewTarget::RecycleBin
                ) {
                    self.state
                        .main_view
                        .scroll_handle
                        .set_offset(gpui::point(px(0.0), px(offset)));
                } else {
                    self.state
                        .main_view
                        .uniform_list_scroll_handle
                        .0
                        .borrow()
                        .base_handle
                        .set_offset(gpui::point(px(0.0), px(offset)));
                }
            }
            if secondary_tick
                || (!self.state.secondary_view.bouncy_scroll.animating
                    && self.state.secondary_view.bouncy_scroll.post_settle_cooldown == 4)
            {
                let offset = self.state.secondary_view.bouncy_scroll.offset;
                self.state
                    .secondary_view
                    .uniform_list_scroll_handle
                    .0
                    .borrow()
                    .base_handle
                    .set_offset(gpui::point(px(0.0), px(offset)));
            }
            if side_pane_tick
                || (!self.state.main_view.side_pane_bouncy_scroll.animating
                    && self.state.main_view.side_pane_bouncy_scroll.post_settle_cooldown == 4)
            {
                let offset = self.state.main_view.side_pane_bouncy_scroll.offset;
                self.state
                    .main_view
                    .side_pane_scroll_handle
                    .set_offset(gpui::point(px(0.0), px(offset)));
            }
            if peek_tick
                || (!self.state.main_view.peek_bouncy_scroll.animating
                    && self.state.main_view.peek_bouncy_scroll.post_settle_cooldown == 4)
            {
                let offset = self.state.main_view.peek_bouncy_scroll.offset;
                self.state
                    .main_view
                    .peek_scroll_handle
                    .set_offset(gpui::point(px(0.0), px(offset)));
            }
            true
        } else {
            false
        }
    }

}
