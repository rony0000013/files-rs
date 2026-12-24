use super::*;

impl AppWindow {
    // ---- Tab Operations ----

    /// Open a new tab with settings page content.
    pub fn open_settings_tab(&mut self, cx: &mut Context<Self>) {
        let nav = self.state.navigation.read(cx);
        let existing_index = nav.tabs.tabs.iter().position(|t| {
            matches!(t.target, crate::ui::views::types::ViewTarget::Settings)
        });

        if let Some(idx) = existing_index {
            self.switch_tab(idx, cx);
        } else {
            let new_idx = self.state.navigation.update(cx, |nav, _cx| {
                nav.tabs.add_settings_tab();
                nav.tabs.active_tab_index
            });
            self.state.tab_drag.new_tab_anim = Some((new_idx, 0.0));
            self.state.main_view.target = crate::ui::views::types::ViewTarget::Settings;
            self.ensure_active_tab_visible(cx);
            self.save_session(cx);
            cx.notify();
        }
        self.refresh_thumbnail_disk_stats(cx);
    }

    /// Open a new tab with the WizTree-style Disk Usage Analyzer for `path`.
    pub fn open_disk_usage_tab(&mut self, path: std::path::PathBuf, cx: &mut Context<Self>) {
        let existing_index = self.state.navigation.read(cx).tabs.tabs.iter().position(|t| {
            matches!(&t.target, crate::ui::views::types::ViewTarget::DiskUsage(p) if p == &path)
        });
        if let Some(idx) = existing_index {
            self.switch_tab(idx, cx);
            return;
        }
        let new_idx = self.state.navigation.update(cx, |nav, _cx| {
            nav.tabs.add_disk_usage_tab(path.clone());
            nav.tabs.active_tab_index
        });
        self.state.tab_drag.new_tab_anim = Some((new_idx, 0.0));
        self.state.main_view.target = crate::ui::views::types::ViewTarget::DiskUsage(path.clone());
        self.state.nav_bar.update_path(FilesPath::new(&path));
        self.start_disk_usage_scan(path, Vec::new(), cx);
        self.ensure_active_tab_visible(cx);
        self.save_session(cx);
        cx.notify();
    }

    pub fn new_tab(&mut self, cx: &mut Context<Self>) {
        let home_path = FilesPath::new("Home");
        let mode = self.state.active_view().view_mode;
        let zoom = self.state.active_view().zoom_level;
        let new_idx = self.state.navigation.update(cx, |nav, _cx| {
            nav.tabs.add_tab_with_zoom(home_path, mode, zoom);
            nav.tabs.active_tab_index
        });
        self.state.tab_drag.new_tab_anim = Some((new_idx, 0.0));
        self.ensure_active_tab_visible(cx);
        self.save_session(cx);
        self.load_tab_thumbnails(cx);
        self.sync_active_tab_to_views(cx);
        cx.notify();
    }

    /// Open a new tab immediately to the right of `from_index` (Files-community "New tab to the right").
    pub fn new_tab_to_right(&mut self, from_index: usize, cx: &mut Context<Self>) {
        let current_path = self.state.active_view().primary_path.clone();
        let mode = self.state.active_view().view_mode;
        let zoom = self.state.active_view().zoom_level;
        let new_idx = self.state.navigation.update(cx, |nav, _cx| {
            nav.tabs
                .add_tab_after(from_index, current_path.clone(), mode, zoom)
        });
        self.state.tab_drag.new_tab_anim = Some((new_idx, 0.0));
        self.ensure_active_tab_visible(cx);
        self.save_session(cx);
        self.load_tab_thumbnails(cx);
        self.sync_active_tab_to_views(cx);
        cx.notify();
    }

    /// Close only this window if other `files-rs` windows are still open, or quit the app if this is the last window.
    pub fn close_window_or_quit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use crate::ui::components::tab_interactions::WindowTabRegistry;
        WindowTabRegistry::unregister(self.state.window_id);
        self.stop_all_file_watchers();
        if WindowTabRegistry::open_window_count() == 0 {
            self.state.session_service.end_session();
            let keep_resident = self
                .state
                .settings
                .read(cx)
                .config
                .experimental
                .leave_app_running_in_background;
            if keep_resident {
                window.remove_window();
            } else {
                cx.quit();
            }
        } else {
            window.remove_window();
        }
    }

    /// Close tab at `index` with access to `Window` so closing the last tab in a secondary window
    /// closes only that window rather than terminating the whole application.
    pub fn close_tab_with_window(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab_count = self.state.navigation.read(cx).tabs.tabs.len();
        if tab_count <= 1 {
            self.close_window_or_quit(window, cx);
            return;
        }
        self.close_tab(index, cx);
    }

    /// Save the outgoing tab's scroll offset and pin its directory snapshot(s) in memory
    /// so switching back to this tab later is instant (< 1ms) even after heavy browsing elsewhere.
    pub(crate) fn save_outgoing_tab_state(&mut self, cx: &mut Context<Self>) {
        let scroll_offset = self.state.main_view.bouncy_scroll.offset;
        self.state.navigation.update(cx, |nav, _cx| {
            nav.tabs.active_tab_mut().scroll_offset_px = scroll_offset;
        });

        let primary_path = self.state.main_view.primary_path.clone();
        if matches!(
            self.state.main_view.target,
            crate::ui::views::types::ViewTarget::Directory(_)
        ) && !self.state.main_view.items.is_empty()
            && self.state.main_view.items.len() <= crate::app_state::MAX_OPEN_TAB_SNAPSHOT_ITEMS
        {
            let snap = crate::app_state::CachedDirSnapshot {
                items: self.state.main_view.items.clone(),
                folder_background: self.state.main_view.folder_background.clone(),
                git_branch: self.state.status_bar.git_branch.clone(),
            };
            self.state.put_dir_snapshot(&primary_path, snap, true);
        }

        if self.state.main_view.pane_type == crate::ui::views::main_view::PaneType::Dual {
            let sec_path = self.state.secondary_view.primary_path.clone();
            if matches!(
                self.state.secondary_view.target,
                crate::ui::views::types::ViewTarget::Directory(_)
            ) && !self.state.secondary_view.items.is_empty()
                && self.state.secondary_view.items.len()
                    <= crate::app_state::MAX_OPEN_TAB_SNAPSHOT_ITEMS
            {
                let snap = crate::app_state::CachedDirSnapshot {
                    items: self.state.secondary_view.items.clone(),
                    folder_background: self.state.secondary_view.folder_background.clone(),
                    git_branch: None,
                };
                self.state.put_dir_snapshot(&sec_path, snap, true);
            }
        }
    }

    pub fn close_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        let tab_count = self.state.navigation.read(cx).tabs.tabs.len();
        if tab_count <= 1 {
            use crate::ui::components::tab_interactions::WindowTabRegistry;
            WindowTabRegistry::unregister(self.state.window_id);
            if WindowTabRegistry::open_window_count() == 0 {
                cx.quit();
            }
            return;
        }
        self.save_outgoing_tab_state(cx);
        let open_paths: Vec<FilesPath> = self.state.navigation.update(cx, |nav, _cx| {
            nav.tabs.close_tab(index);
            let mut paths = Vec::with_capacity(nav.tabs.tabs.len() * 2);
            for t in &nav.tabs.tabs {
                paths.push(t.path.clone());
                if let Some(ref sp) = t.secondary_pane_path {
                    paths.push(sp.clone());
                }
            }
            paths
        });
        self.state.prune_open_tab_snapshots(&open_paths);
        self.clear_tab_hover(cx);
        self.save_session(cx);
        self.clamp_scroll_offset(cx);
        self.ensure_active_tab_visible(cx);
        self.sync_active_tab_to_views(cx);
    }

    pub fn reopen_closed_tab(&mut self, cx: &mut Context<Self>) {
        let reopened_idx = self.state.navigation.update(cx, |nav, _cx| {
            if nav.tabs.reopen_closed_tab() {
                Some(nav.tabs.active_tab_index)
            } else {
                None
            }
        });
        if let Some(new_idx) = reopened_idx {
            self.state.tab_drag.new_tab_anim = Some((new_idx, 0.0));
            self.save_session(cx);
            self.ensure_active_tab_visible(cx);
            self.load_tab_thumbnails(cx);
            self.sync_active_tab_to_views(cx);
        }
    }

    pub fn switch_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        let already_active = self
            .state
            .navigation
            .read(cx)
            .tabs
            .active_tab_index
            == index;
        if already_active {
            return;
        }
        self.save_outgoing_tab_state(cx);
        let is_settings_tab = self.state.navigation.update(cx, |nav, _cx| {
            nav.tabs.switch_tab(index);
            matches!(
                nav.tabs.active_tab().target,
                crate::ui::views::types::ViewTarget::Settings
                    | crate::ui::views::types::ViewTarget::DiskUsage(_)
            )
        });
        if is_settings_tab {
            self.save_session(cx);
        }
        self.ensure_active_tab_visible(cx);
        self.sync_active_tab_to_views(cx);
    }

    /// Returns `true` when omnibar search, filter bar, or non-Path edit mode is currently active.
    #[inline]
    pub(crate) fn has_active_search_or_filter(&self) -> bool {
        self.state.main_view.search_state.is_searching
            || !self.state.main_view.filter_text.is_empty()
            || self.state.main_view.show_filter_bar
            || !self.state.secondary_view.filter_text.is_empty()
            || self.state.secondary_view.show_filter_bar
            || !self.state.nav_bar.search_query.is_empty()
            || !matches!(
                self.state.nav_bar.omnibar_mode,
                crate::ui::components::navigation_bar::OmnibarMode::Path
            )
            || self.state.nav_bar.edit_mode
    }

    /// Synchronize the newly active tab's target, primary path, view mode, zoom, and secondary pane.
    pub(crate) fn sync_active_tab_to_views(&mut self, cx: &mut Context<Self>) {
        let (new_path, tab_target, view_mode, zoom, sec_path, saved_scroll) = {
            let nav = self.state.navigation.read(cx);
            let tab = nav.tabs.active_tab();
            (
                tab.path.clone(),
                tab.target.clone(),
                tab.view_mode,
                tab.zoom_level,
                tab.secondary_pane_path.clone(),
                tab.scroll_offset_px,
            )
        };
        let same_primary = new_path == self.state.main_view.primary_path
            && !matches!(
                tab_target,
                crate::ui::views::types::ViewTarget::Settings
                    | crate::ui::views::types::ViewTarget::DiskUsage(_)
            );
        if self.has_active_search_or_filter() {
            self.reset_search_and_filter_state(same_primary, cx);
        }
        self.state.main_view.target = tab_target.clone();
        self.state.main_view.view_mode = view_mode;
        self.state.main_view.zoom_level = zoom;
        if sec_path.is_some() {
            self.state.main_view.pane_type = crate::ui::views::main_view::PaneType::Dual;
            self.state.navigation.update(cx, |nav, _cx| {
                if nav.pane_layout == PaneLayout::Single {
                    nav.pane_layout = PaneLayout::DualHorizontal;
                }
            });
        } else {
            self.state.main_view.pane_type = crate::ui::views::main_view::PaneType::Single;
            self.state.main_view.active_pane = crate::core::navigation_manager::PaneFocus::Primary;
            self.state.secondary_view.active_pane = crate::core::navigation_manager::PaneFocus::Primary;
            self.state.navigation.update(cx, |nav, _cx| {
                nav.pane_layout = PaneLayout::Single;
                nav.active_pane = crate::core::navigation_manager::PaneFocus::Primary;
            });
        }
        match tab_target {
            crate::ui::views::types::ViewTarget::Settings => {
                self.state.nav_bar.update_path(FilesPath::from("Settings"));
                cx.notify();
            }
            crate::ui::views::types::ViewTarget::DiskUsage(du_path) => {
                self.state.nav_bar.update_path(FilesPath::new(&du_path));
                let needs_scan = self
                    .state
                    .disk_usage
                    .as_ref()
                    .is_none_or(|d| d.root_path != du_path);
                if needs_scan {
                    self.start_disk_usage_scan(du_path, Vec::new(), cx);
                } else {
                    cx.notify();
                }
            }
            _ => {
                self.navigate_pane(
                    new_path,
                    crate::core::navigation_manager::PaneFocus::Primary,
                    cx,
                );
                if saved_scroll < -0.5 && !self.state.main_view.items.is_empty() {
                    self.state
                        .main_view
                        .bouncy_scroll
                        .set_immediate_offset(saved_scroll);
                    self.state
                        .main_view
                        .uniform_list_scroll_handle
                        .0
                        .borrow()
                        .base_handle
                        .set_offset(gpui::point(gpui::px(0.0), gpui::px(saved_scroll)));
                }
                if self.state.main_view.pane_type
                    == crate::ui::views::main_view::PaneType::Dual
                    && let Some(sp) = sec_path {
                        self.navigate_pane(
                            sp,
                            crate::core::navigation_manager::PaneFocus::Secondary,
                            cx,
                        );
                    }
            }
        }
    }

    pub fn cycle_tab_next(&mut self, cx: &mut Context<Self>) {
        let use_mru = self
            .state
            .settings
            .read(cx)
            .config
            .session
            .mru_tab_cycle;
        self.save_outgoing_tab_state(cx);
        self.state.navigation.update(cx, |nav, _cx| {
            if use_mru {
                nav.tabs.next_tab_mru();
            } else {
                nav.tabs.next_tab();
            }
        });
        self.save_session(cx);
        self.ensure_active_tab_visible(cx);
        self.sync_active_tab_to_views(cx);
    }

    pub fn cycle_tab_prev(&mut self, cx: &mut Context<Self>) {
        let use_mru = self
            .state
            .settings
            .read(cx)
            .config
            .session
            .mru_tab_cycle;
        self.save_outgoing_tab_state(cx);
        self.state.navigation.update(cx, |nav, _cx| {
            if use_mru {
                nav.tabs.previous_tab_mru();
            } else {
                nav.tabs.previous_tab();
            }
        });
        self.save_session(cx);
        self.ensure_active_tab_visible(cx);
        self.sync_active_tab_to_views(cx);
    }

    pub fn move_active_tab_left(&mut self, cx: &mut Context<Self>) {
        let win_w = f32::from(self.state.last_window_size.width).max(800.0);
        let (tab_count, pinned_count, from) = {
            let nav = self.state.navigation.read(cx);
            (
                nav.tabs.tabs.len(),
                nav.tabs.tabs.iter().filter(|t| t.pinned).count(),
                nav.tabs.active_tab_index,
            )
        };
        let moved = self
            .state
            .navigation
            .update(cx, |nav, _cx| nav.tabs.move_active_tab_left());
        if moved {
            let metrics = crate::ui::components::tab_bar::compute_strip_metrics(
                win_w,
                tab_count,
                pinned_count,
            );
            self.record_slot_swap_animation(from, from.saturating_sub(1), metrics.tab_w, tab_count);
            self.ensure_active_tab_visible(cx);
            self.save_session(cx);
            cx.notify();
        }
    }

    pub fn move_active_tab_right(&mut self, cx: &mut Context<Self>) {
        let win_w = f32::from(self.state.last_window_size.width).max(800.0);
        let (tab_count, pinned_count, from) = {
            let nav = self.state.navigation.read(cx);
            (
                nav.tabs.tabs.len(),
                nav.tabs.tabs.iter().filter(|t| t.pinned).count(),
                nav.tabs.active_tab_index,
            )
        };
        let moved = self
            .state
            .navigation
            .update(cx, |nav, _cx| nav.tabs.move_active_tab_right());
        if moved {
            let metrics = crate::ui::components::tab_bar::compute_strip_metrics(
                win_w,
                tab_count,
                pinned_count,
            );
            self.record_slot_swap_animation(from, (from + 1).min(tab_count - 1), metrics.tab_w, tab_count);
            self.ensure_active_tab_visible(cx);
            self.save_session(cx);
            cx.notify();
        }
    }

    /// Record smooth horizontal slot-shift offsets when a tab moves from `from_idx` to `to_idx`.
    pub(super) fn record_slot_swap_animation(
        &mut self,
        from_idx: usize,
        to_idx: usize,
        tab_w: f32,
        tab_count: usize,
    ) {
        if self.state.tab_drag.slot_shift_offsets.len() != tab_count {
            self.state.tab_drag.slot_shift_offsets.resize(tab_count, 0.0);
        }
        if from_idx < to_idx {
            for i in from_idx..to_idx {
                if let Some(slot) = self.state.tab_drag.slot_shift_offsets.get_mut(i) {
                    *slot += tab_w;
                }
            }
        } else if from_idx > to_idx {
            for i in (to_idx + 1)..=from_idx {
                if let Some(slot) = self.state.tab_drag.slot_shift_offsets.get_mut(i) {
                    *slot -= tab_w;
                }
            }
        }
    }

    /// Load folder thumbnails for all open tabs (for tab bar icons).
    #[cfg(windows)]
    pub fn load_tab_thumbnails(&mut self, cx: &mut Context<Self>) {
        use crate::app_state::icons_cache_dir;
        use crate::platform::thumbnail_service::ThumbnailSize;

        let tab_paths: Vec<FilesPath> = {
            let nav = self.state.navigation.read(cx);
            nav.tabs.tabs.iter().map(|t| t.path.clone()).collect()
        };
        if tab_paths.is_empty() {
            return;
        }

        let thumbnail_service = self.state.thumbnail_service.clone();
        let tab_cache = self.state.tab_thumbnail_cache.clone();
        let icon_dir = icons_cache_dir();
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();

        let bg = cx.background_executor().spawn(async move {
            let com_init = unsafe {
                windows::Win32::System::Com::CoInitializeEx(
                    None,
                    windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
                )
            };
            struct ComGuard(bool);
            impl Drop for ComGuard {
                fn drop(&mut self) {
                    if self.0 {
                        unsafe { windows::Win32::System::Com::CoUninitialize() };
                    }
                }
            }
            let _com_guard = ComGuard(com_init.is_ok());

            let mut loaded_any = false;
            for path in &tab_paths {
                if let Ok(cache) = tab_cache.lock()
                    && cache.contains_key(path) {
                        continue;
                    }

                let cached_png = icon_dir.join(format!(
                    "tab_{}.png",
                    crate::app_state::disk_cache_key(path)
                ));
                if cached_png.exists() {
                    if let Ok(mut cache) = tab_cache.lock() {
                        if cache.len() >= 256
                            && let Some(evict_key) = cache.keys().next().cloned() {
                                cache.remove(&evict_key);
                            }
                        cache.insert(path.clone(), cached_png);
                        loaded_any = true;
                    }
                    continue;
                }

                if let Ok(thumb) = thumbnail_service.extract_thumbnail(path, ThumbnailSize::Small) {
                    use image::{ImageBuffer, Rgba};
                    let w = thumb.width;
                    let h = thumb.height;
                    if w > 0 && h > 0 && thumb.data.len() as u32 >= w * h * 4 {
                        let mut rgba_data = thumb.data.clone();
                        for ch in rgba_data.as_chunks_mut::<4>().0 {
                            ch.swap(0, 2);
                        }
                        if let Some(img) = ImageBuffer::<Rgba<u8>, _>::from_raw(w, h, rgba_data)
                            && img.save(&cached_png).is_ok()
                                && let Ok(mut cache) = tab_cache.lock() {
                                    if cache.len() >= 256
                                        && let Some(evict_key) = cache.keys().next().cloned() {
                                            cache.remove(&evict_key);
                                        }
                                    cache.insert(path.clone(), cached_png);
                                    loaded_any = true;
                                }
                    }
                }
            }
            loaded_any
        });

        cx.foreground_executor()
            .spawn(async move {
                if bg.await {
                    let _ = weak.update(&mut async_cx, |_this, cx| cx.notify());
                }
            })
            .detach();
    }

    #[cfg(not(windows))]
    pub fn load_tab_thumbnails(&mut self, _cx: &mut Context<Self>) {}

    /// Extract Windows Shell icons (`shell32_<key>.png`, 32px) for sidebar drives, Quick Access,
    /// pinned folders, and expanded tree nodes, caching them on `SidebarState::shell_icons` and
    /// mirroring into `MainViewState::home_shell_icons`.
    #[cfg(windows)]
    pub fn load_sidebar_shell_icons(&mut self, cx: &mut Context<Self>) {
        use crate::app_state::{disk_cache_key, icons_cache_dir};
        use crate::platform::thumbnail_service::StaThumbnailPool;
        use std::collections::HashSet;

        let mut seen = HashSet::new();
        let pending_paths: Vec<FilesPath> = self
            .state
            .sidebar
            .collect_shell_icon_paths()
            .into_iter()
            .filter(|p| !self.state.sidebar.shell_icons.contains_key(p) && seen.insert(p.clone()))
            .collect();

        if pending_paths.is_empty() {
            if self.state.main_view.home_shell_icons.len() < self.state.sidebar.shell_icons.len() {
                self.state.main_view.home_shell_icons = self.state.sidebar.shell_icons.clone();
                cx.notify();
            }
            return;
        }

        let thumbnail_service = self.state.thumbnail_service.clone();
        let icon_dir = icons_cache_dir();
        let this_weak = cx.weak_entity();
        let mut async_cx = cx.to_async();

        cx.foreground_executor()
            .spawn(async move {
                let extracted: Vec<(FilesPath, std::path::PathBuf)> = async_cx
                    .background_executor()
                    .spawn(async move {
                        let (tx, rx) =
                            std::sync::mpsc::channel::<Option<(FilesPath, std::path::PathBuf)>>();
                        let total = pending_paths.len();
                        let pool = StaThumbnailPool::global();

                        for path in pending_paths {
                            let tx = tx.clone();
                            let svc = thumbnail_service.clone();
                            let dir = icon_dir.clone();
                            pool.spawn(move || {
                                let cached_png =
                                    dir.join(format!("shell32_{}.png", disk_cache_key(&path)));
                                if svc.extract_shell_icon_to_png(&path, &cached_png, 32) {
                                    let _ = tx.send(Some((path, cached_png)));
                                } else {
                                    let _ = tx.send(None);
                                }
                            });
                        }
                        drop(tx);

                        let mut pairs = Vec::with_capacity(total);
                        for _ in 0..total {
                            match rx.recv() {
                                Ok(Some(pair)) => pairs.push(pair),
                                Ok(None) => {}
                                Err(_) => break,
                            }
                        }
                        pairs
                    })
                    .await;

                if extracted.is_empty() {
                    return;
                }

                this_weak
                    .update(&mut async_cx, |this, cx| {
                        for (path, cached_png) in extracted {
                            this.state.sidebar.shell_icons.insert(path, cached_png);
                        }
                        this.state.main_view.home_shell_icons =
                            this.state.sidebar.shell_icons.clone();
                        cx.notify();
                    })
                    .ok();
            })
            .detach();
    }

    #[cfg(not(windows))]
    pub fn load_sidebar_shell_icons(&mut self, _cx: &mut Context<Self>) {}

    // ---- Dual-Pane (Split View) Operations ----

    /// Ensure the secondary pane is initialized and loaded when entering Dual-Pane mode.
    pub fn sync_secondary_pane_on_split(&mut self, cx: &mut Context<Self>) {
        let primary_path = self.state.main_view.primary_path.clone();
        let existing_sec = self
            .state
            .navigation
            .read(cx)
            .tabs
            .active_tab()
            .secondary_pane_path
            .clone();

        let target_sec = match existing_sec {
            Some(ref p) if !p.as_path().as_os_str().is_empty() => p.clone(),
            _ => NavigationService::get_parent_path(&primary_path).unwrap_or(primary_path),
        };

        self.navigate_pane(
            target_sec,
            crate::core::navigation_manager::PaneFocus::Secondary,
            cx,
        );
    }

    pub fn toggle_dual_pane(&mut self, cx: &mut Context<Self>) {
        self.state.navigation.update(cx, |nav, _cx| {
            nav.toggle_dual_pane();
        });
        let (layout, active_pane) = {
            let nav = self.state.navigation.read(cx);
            (nav.pane_layout, nav.active_pane)
        };
        self.state.main_view.pane_type = match layout {
            PaneLayout::Single => crate::ui::views::main_view::PaneType::Single,
            _ => crate::ui::views::main_view::PaneType::Dual,
        };
        self.state.main_view.active_pane = active_pane;
        if self.state.main_view.pane_type == crate::ui::views::main_view::PaneType::Dual {
            self.sync_secondary_pane_on_split(cx);
            self.focus_pane(crate::core::navigation_manager::PaneFocus::Secondary, cx);
        } else {
            self.state.navigation.update(cx, |nav, _cx| {
                nav.tabs.active_tab_mut().secondary_pane_path = None;
            });
            self.focus_pane(crate::core::navigation_manager::PaneFocus::Primary, cx);
        }
        self.save_session(cx);
        cx.notify();
    }

    /// Set the active pane in Dual-Pane mode and sync the navigation bar, sidebar, and status bar.
    pub fn focus_pane(
        &mut self,
        pane_focus: crate::core::navigation_manager::PaneFocus,
        cx: &mut Context<Self>,
    ) {
        let effective = if self.state.main_view.pane_type
            == crate::ui::views::main_view::PaneType::Dual
        {
            pane_focus
        } else {
            crate::core::navigation_manager::PaneFocus::Primary
        };
        let changed = self.state.main_view.active_pane != effective;
        if !changed {
            return;
        }
        self.commit_rename_if_active(cx);
        self.state.main_view.active_pane = effective;
        self.state.secondary_view.active_pane = effective;
        self.state.navigation.update(cx, |nav, _cx| {
            nav.active_pane = effective;
        });

        let pane_path = self.state.pane_view(effective).primary_path.clone();
        self.state.nav_bar.update_path(pane_path.clone());
        self.state.sidebar.set_active(&pane_path);

        let view_ref = self.state.pane_view(effective);
        let total = view_ref.items.len();
        let folders = view_ref
            .items
            .iter()
            .filter(|i| matches!(i.file_type, FileType::Directory))
            .count();
        let files = total - folders;
        self.state.status_bar.sync(total, folders, files);
        self.sync_pane_selection_model(effective, cx);
        self.sync_side_pane_for_active_pane(cx);

        let git_path = pane_path.clone();
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            GitService::get_branch(&git_path)
        });
        cx.foreground_executor()
            .spawn(async move {
                let branch = bg.await;
                weak.update(&mut async_cx, |this, cx| {
                    if this.state.active_pane_focus() == effective {
                        this.state.status_bar.show_git_actions = branch.is_some();
                        this.state.status_bar.git_branch = branch;
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();

        self.save_session(cx);
        cx.notify();
    }

    /// Synchronize the shared right-hand Details / Preview pane with the currently focused pane's selection.
    pub(crate) fn sync_side_pane_for_active_pane(&mut self, cx: &mut Context<Self>) {
        let pane_focus = self.state.active_pane_focus();
        let single_item = {
            let view = self.state.pane_view(pane_focus);
            if view.selected_indices.len() == 1 {
                view.selected_indices
                    .iter()
                    .next()
                    .and_then(|&idx| view.items.get(idx))
                    .map(|item| {
                        (
                            item.path.clone(),
                            matches!(item.file_type, FileType::File),
                        )
                    })
            } else {
                None
            }
        };

        let preview_visible = !matches!(
            self.state.main_view.side_pane,
            crate::ui::views::main_view::SidePaneMode::None
        ) || self.state.main_view.show_peek_modal;

        if let Some((item_path, is_file)) = single_item {
            if preview_visible {
                if is_file {
                    self.load_preview_content(item_path.clone(), cx);
                } else {
                    self.state.main_view.preview_text =
                        Some("Loading folder contents...".to_string());
                    self.load_folder_preview(item_path.clone(), cx);
                }
                self.update_details_cache_from_path(&item_path, cx);
            }
        } else {
            self.state.main_view.preview_text = None;
            self.state.main_view.preview_content =
                crate::ui::views::main_view::PreviewContent::default();
            self.state.main_view.details_cache = DetailsPaneCache::default();
            if preview_visible {
                let dir_path = self.state.pane_view(pane_focus).primary_path.clone();
                let is_real_dir = !dir_path.as_path().as_os_str().is_empty()
                    && crate::storage::folder_size::peek_cached_size(dir_path.as_path()).is_none()
                    && !matches!(
                        self.state.pane_view(pane_focus).target,
                        crate::ui::views::types::ViewTarget::Home
                            | crate::ui::views::types::ViewTarget::Settings
                            | crate::ui::views::types::ViewTarget::DiskUsage(_)
                            | crate::ui::views::types::ViewTarget::RecycleBin
                    );
                if is_real_dir {
                    let weak = cx.weak_entity();
                    let mut async_cx = cx.to_async();
                    let bg = cx.background_executor().spawn(async move {
                        let _ = crate::storage::folder_size::FolderSizeService::calculate_size(
                            &dir_path,
                        )
                        .await;
                    });
                    cx.foreground_executor()
                        .spawn(async move {
                            bg.await;
                            let _ = weak.update(&mut async_cx, |_this, cx| cx.notify());
                        })
                        .detach();
                }
            }
        }
    }

    /// Switch focus between Primary and Secondary panes (Tab / F6).
    pub fn switch_pane_focus(&mut self, cx: &mut Context<Self>) {
        if self.state.main_view.pane_type != crate::ui::views::main_view::PaneType::Dual {
            return;
        }
        let next = match self.state.main_view.active_pane {
            crate::core::navigation_manager::PaneFocus::Primary => {
                crate::core::navigation_manager::PaneFocus::Secondary
            }
            crate::core::navigation_manager::PaneFocus::Secondary => {
                crate::core::navigation_manager::PaneFocus::Primary
            }
        };
        self.focus_pane(next, cx);
    }

    /// Close one of the panes in Dual-Pane mode. If Primary is closed, Secondary is promoted to Primary.
    pub fn close_dual_pane(
        &mut self,
        closed_pane: crate::core::navigation_manager::PaneFocus,
        cx: &mut Context<Self>,
    ) {
        if self.state.main_view.pane_type != crate::ui::views::main_view::PaneType::Dual {
            return;
        }
        if closed_pane == crate::core::navigation_manager::PaneFocus::Primary {
            let sec_path = self.state.secondary_view.primary_path.clone();
            let sec_items = self.state.secondary_view.items.clone();
            let sec_sel = self.state.secondary_view.selected_indices.clone();
            self.state.main_view.primary_path = sec_path.clone();
            self.state.main_view.items = sec_items.clone();
            self.state.main_view.selected_indices = sec_sel.clone();
            self.state.main_view.bump_items_revision();
            self.state.file_items.update(cx, |m, _| {
                m.items = sec_items;
                m.selected_indices = sec_sel;
            });
            self.state.navigation.update(cx, |nav, _cx| {
                nav.tabs.active_tab_mut().path = sec_path;
            });
        }
        self.stop_file_watcher(true);
        self.state.navigation.update(cx, |nav, _cx| {
            nav.pane_layout = PaneLayout::Single;
            nav.active_pane = crate::core::navigation_manager::PaneFocus::Primary;
            nav.tabs.active_tab_mut().secondary_pane_path = None;
        });
        self.state.main_view.pane_type = crate::ui::views::main_view::PaneType::Single;
        self.state.main_view.secondary_path = None;
        self.focus_pane(crate::core::navigation_manager::PaneFocus::Primary, cx);
        self.save_session(cx);
        cx.notify();
    }

    /// Show a context menu for a tab at the given screen position.
    pub fn show_tab_context_menu(
        &mut self,
        tab_index: usize,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.clear_tab_hover(cx);
        let (tab_count, is_pinned, can_reopen_closed) = {
            let nav = self.state.navigation.read(cx);
            let tc = nav.tabs.tabs.len();
            let pinned = nav
                .tabs
                .tabs
                .get(tab_index)
                .map(|t| t.pinned)
                .unwrap_or(false);
            let reopen = !nav.tabs.closed_tabs.is_empty();
            (tc, pinned, reopen)
        };
        let other_windows: Vec<(u64, String)> =
            crate::ui::components::tab_interactions::WindowTabRegistry::other_windows(
                self.state.window_id,
            )
            .into_iter()
            .map(|w| (w.window_id, w.active_tab_title))
            .collect();

        self.state.active_dialog = Some(DialogType::TabContextMenu {
            tab_index,
            position,
            tab_count,
            is_pinned,
            can_reopen_closed,
            other_windows,
        });
        cx.notify();
    }

    /// Toggle the tab actions & all-tabs dropdown menu.
    pub fn toggle_tab_actions_menu(&mut self, cx: &mut Context<Self>) {
        self.clear_tab_hover(cx);
        if matches!(
            self.state.active_dialog,
            Some(DialogType::TabActionsDropdown { .. })
        ) {
            self.state.active_dialog = None;
        } else {
            let position = Point {
                x: px(4.0),
                y: px(40.0),
            };
            let (open_tabs, can_reopen_closed) = {
                let nav = self.state.navigation.read(cx);
                let active_idx = nav.tabs.active_tab_index;
                let tabs = nav
                    .tabs
                    .tabs
                    .iter()
                    .enumerate()
                    .map(|(idx, t)| {
                        let label = crate::ui::components::tab_bar::tab_display_label(t);
                        let path_s = t.path.to_string_lossy().to_string();
                        (idx, label, path_s, idx == active_idx, t.pinned)
                    })
                    .collect();
                (tabs, !nav.tabs.closed_tabs.is_empty())
            };
            let is_dual_pane =
                self.state.main_view.pane_type == crate::ui::views::main_view::PaneType::Dual;
            self.state.active_dialog = Some(DialogType::TabActionsDropdown {
                position,
                open_tabs,
                can_reopen_closed,
                is_dual_pane,
            });
        }
        cx.notify();
    }

    /// Toggle window maximize/restore state.
    #[cfg(target_os = "windows")]
    pub fn toggle_maximize(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use raw_window_handle::HasWindowHandle;
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{
            IsZoomed, ShowWindowAsync, SW_MAXIMIZE, SW_RESTORE,
        };

        if let Ok(raw_handle) = HasWindowHandle::window_handle(window)
            && let raw_window_handle::RawWindowHandle::Win32(win32) = raw_handle.as_raw() {
                unsafe {
                    let hwnd = HWND(win32.hwnd.get() as *mut _);
                    if IsZoomed(hwnd).as_bool() {
                        let _ = ShowWindowAsync(hwnd, SW_RESTORE);
                        self.state.is_maximized = false;
                    } else {
                        let _ = ShowWindowAsync(hwnd, SW_MAXIMIZE);
                        self.state.is_maximized = true;
                    }
                }
            }
        cx.notify();
    }

    #[cfg(not(target_os = "windows"))]
    pub fn toggle_maximize(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.is_maximized = !self.state.is_maximized;
        window.zoom_window();
        cx.notify();
    }

    /// Start dragging a tab (records initial cursor position).
    pub fn start_tab_drag(&mut self, tab_index: usize, cx: &mut Context<Self>) {
        let x = self.state.tab_drag.current_x;
        let y = self.state.tab_drag.current_y;
        self.start_tab_drag_at(tab_index, x, y, cx);
    }

    /// Start dragging a tab at explicit coordinates `(x, y)`.
    pub fn start_tab_drag_at(
        &mut self,
        tab_index: usize,
        x: f32,
        y: f32,
        cx: &mut Context<Self>,
    ) {
        self.start_tab_drag_with_offset(tab_index, x, y, 60.0, cx);
    }

    /// Start dragging a tab at explicit coordinates `(x, y)` with `grab_offset_x` relative to the tab's left edge.
    pub fn start_tab_drag_with_offset(
        &mut self,
        tab_index: usize,
        x: f32,
        y: f32,
        grab_offset_x: f32,
        cx: &mut Context<Self>,
    ) {
        self.clear_tab_hover(cx);
        let tab_count = self.state.navigation.read(cx).tabs.tabs.len();
        self.state.tab_drag.dragged_index = Some(tab_index);
        self.state.tab_drag.initial_index = Some(tab_index);
        self.state.tab_drag.drop_target_index = Some(tab_index);
        self.state.tab_drag.grab_offset_x = grab_offset_x;
        self.state.tab_drag.is_dragging = true;
        self.state.tab_drag.drag_active = false;
        self.state.tab_drag.is_dragging_out = false;
        self.state.tab_drag.drag_start_x = x;
        self.state.tab_drag.drag_start_y = y;
        self.state.tab_drag.current_x = x;
        self.state.tab_drag.current_y = y;
        self.state.tab_drag.screen_x = f32::from(self.state.last_window_origin.x) + x;
        self.state.tab_drag.screen_y = f32::from(self.state.last_window_origin.y) + y;
        self.state.tab_drag.drag_start_time = Some(std::time::Instant::now());
        self.state.tab_drag.slot_shift_offsets = vec![0.0; tab_count];
        self.state.tab_drag.cross_window_target = None;
        cx.notify();
    }

    /// Handle pointer movement over tab `tab_index`:
    /// - If dragging a tab, updates tab drag position / live reorder / cross-window target.
    /// - If dragging files/folders, highlights `tab_index` and starts a 500ms hover-to-switch timer.
    /// - Otherwise, starts a 400ms hover timer for the rich Tab Hover Preview Card.
    pub fn on_tab_mouse_move(
        &mut self,
        tab_index: usize,
        tab_left_x: f32,
        x: f32,
        y: f32,
        window_width: f32,
        cx: &mut Context<Self>,
    ) {
        if self.state.tab_drag.is_dragging {
            self.update_tab_drag_with_width(x, y, window_width, cx);
            return;
        }

        // Case 2: User is dragging files/folders from the file view over a tab
        if self.is_dragging() {
            self.state.tab_drag.file_drag_over_new_tab_btn = false;
            if self.state.tab_drag.file_drag_over_tab != Some(tab_index) {
                self.state.tab_drag.file_drag_over_tab = Some(tab_index);
                self.state.tab_drag.hovered_tab_index = Some(tab_index);
                self.state.tab_drag.hovered_tab_since = Some(std::time::Instant::now());
                self.tab_hover_timer_task = None;

                let mut async_app = cx.to_async();
                let task = cx.spawn(
                    move |this_weak: WeakEntity<Self>, _: &mut AsyncApp| async move {
                        async_app
                            .background_executor()
                            .timer(std::time::Duration::from_millis(500))
                            .await;
                        let _ = this_weak.update(&mut async_app, |this, cx| {
                            if this.is_dragging()
                                && this.state.tab_drag.file_drag_over_tab == Some(tab_index)
                            {
                                // Auto-switch to the hovered tab so files can be dropped inside it
                                this.switch_tab(tab_index, cx);
                            }
                        });
                    },
                );
                self.tab_hover_timer_task = Some(task);
                cx.notify();
            }
            return;
        }

        // Case 3: Normal pointer hover over tab -> schedule rich Tab Hover Preview Card
        self.state.tab_drag.hovered_tab_left_x = tab_left_x;
        if self.state.tab_drag.hovered_tab_index != Some(tab_index) {
            self.state.tab_drag.hovered_tab_index = Some(tab_index);
            self.state.tab_drag.hovered_tab_since = Some(std::time::Instant::now());
            self.state.tab_drag.show_tab_hover_card = false;
            self.tab_hover_timer_task = None;

            let mut async_app = cx.to_async();
            let task = cx.spawn(
                move |this_weak: WeakEntity<Self>, _: &mut AsyncApp| async move {
                    async_app
                        .background_executor()
                        .timer(std::time::Duration::from_millis(420))
                        .await;
                    let _ = this_weak.update(&mut async_app, |this, cx| {
                        if !this.state.tab_drag.is_dragging
                            && !this.is_dragging()
                            && this.state.active_dialog.is_none()
                            && this.state.tab_drag.hovered_tab_index == Some(tab_index)
                        {
                            this.state.tab_drag.show_tab_hover_card = true;
                            cx.notify();
                        }
                    });
                },
            );
            self.tab_hover_timer_task = Some(task);
            cx.notify();
        }
    }

    /// Clear tab hover preview card and file-drag-over-tab highlights when the cursor leaves the tabs.
    pub fn clear_tab_hover(&mut self, cx: &mut Context<Self>) {
        let had_hover = self.state.tab_drag.hovered_tab_index.is_some()
            || self.state.tab_drag.show_tab_hover_card
            || self.state.tab_drag.file_drag_over_tab.is_some()
            || self.state.tab_drag.file_drag_over_new_tab_btn;
        self.tab_hover_timer_task = None;
        self.state.tab_drag.hovered_tab_index = None;
        self.state.tab_drag.hovered_tab_since = None;
        self.state.tab_drag.show_tab_hover_card = false;
        self.state.tab_drag.file_drag_over_tab = None;
        self.state.tab_drag.file_drag_over_new_tab_btn = false;
        if had_hover {
            cx.notify();
        }
    }

    /// Drop currently dragged files/folders onto tab `tab_index` (moves/copies them into that tab's directory).
    pub fn drop_files_onto_tab(&mut self, tab_index: usize, cx: &mut Context<Self>) {
        let dest_dir_opt = self
            .state
            .navigation
            .read(cx)
            .tabs
            .tabs
            .get(tab_index)
            .map(|t| t.path.as_path().to_path_buf());
        let (indices, snapped_paths, is_copy) = {
            let ds = &self.state.main_view.drag_state;
            (ds.indices.clone(), ds.paths.clone(), ds.is_copy)
        };
        let mut sources: Vec<std::path::PathBuf> = snapped_paths
            .into_iter()
            .map(|p| p.as_path().to_path_buf())
            .collect();
        if sources.is_empty() {
            let active_view = self.state.active_view();
            sources = indices
                .iter()
                .filter_map(|&idx| active_view.items.get(idx))
                .map(|it| it.path.as_path().to_path_buf())
                .collect();
        }

        self.state.main_view.drag_end();
        self.clear_tab_hover(cx);

        if let Some(dest_dir) = dest_dir_opt {
            let filtered_sources: Vec<std::path::PathBuf> = sources
                .into_iter()
                .filter(|src| src != &dest_dir && src.parent() != Some(dest_dir.as_path()))
                .collect();
            if !filtered_sources.is_empty() && dest_dir.is_dir() {
                let progress_engine = self.state.progress_engine.clone();
                let this_weak = cx.weak_entity();
                let mut async_cx = cx.to_async();
                let total = filtered_sources.len();
                cx.foreground_executor()
                    .spawn(async move {
                        use crate::core::progress::OpKind;
                        use crate::core::transfer::{
                            TransferOutcome, run_copy_job_recorded_rt, run_move_job_recorded_rt,
                        };
                        use crate::core::undo_redo::{CopyFilesAction, MoveFilesAction};
                        let (op_label, kind) = if is_copy {
                            ("Copy", OpKind::Copy)
                        } else {
                            ("Move", OpKind::Move)
                        };
                        let job_id = progress_engine
                            .start_job(format!("{} ({} items)", op_label, total), kind)
                            .await;
                        let (outcome, pairs) = if is_copy {
                            run_copy_job_recorded_rt(
                                progress_engine.clone(),
                                job_id,
                                filtered_sources,
                                dest_dir,
                            )
                            .await
                        } else {
                            run_move_job_recorded_rt(
                                progress_engine.clone(),
                                job_id,
                                filtered_sources,
                                dest_dir,
                            )
                            .await
                        };
                        match outcome {
                            TransferOutcome::Done => progress_engine.complete_job(job_id).await,
                            TransferOutcome::Cancelled => {
                                let _ = this_weak.update(&mut async_cx, |this, cx| {
                                    this.state.status_center.update_job(
                                        job_id,
                                        crate::core::progress::OperationStatus::Cancelled,
                                    );
                                    cx.notify();
                                });
                            }
                            TransferOutcome::Failed(reason) => {
                                progress_engine.fail_job(job_id, reason).await
                            }
                        }
                        let _ = this_weak.update(&mut async_cx, |this, cx| {
                            if !pairs.is_empty() {
                                if is_copy {
                                    this.state.undo_redo.record_executed(Box::new(
                                        CopyFilesAction { pairs },
                                    ));
                                } else {
                                    this.state.undo_redo.record_executed(Box::new(
                                        MoveFilesAction { pairs },
                                    ));
                                }
                            }
                            this.refresh(cx);
                            if matches!(
                                this.state.main_view.pane_type,
                                crate::ui::views::main_view::PaneType::Dual
                            ) {
                                this.refresh_secondary_pane(cx);
                            }
                        });
                    })
                    .detach();
            }
        }
        cx.notify();
    }

    /// Drop dragged folder(s) onto the `+` (New Tab) button to open them as new tabs (Files-community parity).
    pub fn drop_files_onto_new_tab_button(&mut self, cx: &mut Context<Self>) {
        let (indices, snapped_paths) = {
            let ds = &self.state.main_view.drag_state;
            (ds.indices.clone(), ds.paths.clone())
        };
        let mut dirs_to_open: Vec<FilesPath> = snapped_paths
            .into_iter()
            .filter(|p| p.as_path().is_dir())
            .collect();
        if dirs_to_open.is_empty() {
            let active_view = self.state.active_view();
            dirs_to_open = indices
                .iter()
                .filter_map(|&idx| active_view.items.get(idx))
                .filter(|it| matches!(it.file_type, FileType::Directory))
                .map(|it| it.path.clone())
                .collect();
        }

        self.state.main_view.drag_end();
        self.clear_tab_hover(cx);

        for dir_path in dirs_to_open {
            self.open_in_new_tab(dir_path, cx);
        }
        cx.notify();
    }

    /// Clear `external_drop_preview` on any target window we were previously hovering over.
    pub(super) fn clear_external_drop_preview_on_target(&mut self, cx: &mut Context<Self>) {
        if let Some(prev_target) = self.state.tab_drag.cross_window_target.take() {
            let _ = prev_target.target_weak.update(cx, |target_win, tcx| {
                if target_win.state.tab_drag.external_drop_preview.is_some() {
                    target_win.state.tab_drag.external_drop_preview = None;
                    tcx.notify();
                }
            });
        }
    }

    /// Update tab drag position using the current window width for responsive tab metrics.
    pub fn update_tab_drag(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        let win_w = f32::from(self.state.last_window_size.width).max(800.0);
        self.update_tab_drag_with_width(x, y, win_w, cx);
    }

    /// Update tab drag position with explicit `window_width`. Performs live animated tab reordering
    /// inside the strip, edge auto-scroll, and cross-window tab bar hit-testing when dragged out.
    pub fn update_tab_drag_with_width(
        &mut self,
        x: f32,
        y: f32,
        window_width: f32,
        cx: &mut Context<Self>,
    ) {
        if !self.state.tab_drag.is_dragging {
            return;
        }
        self.state.tab_drag.current_x = x;
        self.state.tab_drag.current_y = y;
        self.state.tab_drag.screen_x = f32::from(self.state.last_window_origin.x) + x;
        self.state.tab_drag.screen_y = f32::from(self.state.last_window_origin.y) + y;

        if !self.state.tab_drag.drag_active {
            let dx = x - self.state.tab_drag.drag_start_x;
            let dy = y - self.state.tab_drag.drag_start_y;
            if dx * dx + dy * dy > 25.0 {
                self.state.tab_drag.drag_active = true;
            }
        }

        if self.state.tab_drag.drag_active {
            let win_h = f32::from(self.state.last_window_size.height).max(400.0);
            let outside_strip = y < -14.0
                || y > 54.0
                || x < -24.0
                || x > window_width + 24.0
                || y > win_h;
            self.state.tab_drag.is_dragging_out = outside_strip;

            let (tab_count, pinned_count, dragged_label) = {
                let nav = self.state.navigation.read(cx);
                let tc = nav.tabs.tabs.len();
                let pc = nav.tabs.tabs.iter().filter(|t| t.pinned).count();
                let lbl = self
                    .state
                    .tab_drag
                    .dragged_index
                    .and_then(|di| nav.tabs.tabs.get(di))
                    .map(crate::ui::components::tab_bar::tab_display_label)
                    .unwrap_or_else(|| "Tab".to_string());
                (tc, pc, lbl)
            };

            let metrics = crate::ui::components::tab_bar::compute_strip_metrics(
                window_width,
                tab_count,
                pinned_count,
            );

            // Auto-scroll strip when dragging near left/right edges in overflow mode
            if metrics.tabs_overflow && !outside_strip {
                let strip_left = metrics.strip_start_x;
                let strip_right = strip_left + metrics.strip_viewport_w;
                if x < strip_left + 32.0 {
                    self.state.tab_drag.scroll_target =
                        (self.state.tab_drag.scroll_target - 14.0).max(0.0);
                } else if x > strip_right - 32.0 {
                    self.state.tab_drag.scroll_target =
                        (self.state.tab_drag.scroll_target + 14.0).min(metrics.max_scroll);
                }
            }

            if outside_strip {
                // Check if cursor is hovering over ANOTHER open files-rs window's tab bar!
                let hit =
                    crate::ui::components::tab_interactions::WindowTabRegistry::hit_test_other_window_tab_bar(
                        self.state.window_id,
                        self.state.tab_drag.screen_x,
                        self.state.tab_drag.screen_y,
                    );
                if let Some(target) = hit {
                    if self
                        .state
                        .tab_drag
                        .cross_window_target
                        .as_ref()
                        .map(|t| t.target_window_id != target.target_window_id)
                        .unwrap_or(false)
                    {
                        self.clear_external_drop_preview_on_target(cx);
                    }
                    let insert_idx = target.insert_index;
                    let local_x = target.local_x;
                    let lbl_clone = dragged_label.clone();
                    let _ = target.target_weak.update(cx, |target_win, tcx| {
                        target_win.state.tab_drag.external_drop_preview =
                            Some((insert_idx, lbl_clone, local_x));
                        tcx.notify();
                    });
                    self.state.tab_drag.cross_window_target = Some(target);
                } else {
                    self.clear_external_drop_preview_on_target(cx);
                }
            } else {
                self.clear_external_drop_preview_on_target(cx);

                if tab_count > 0 {
                    let rel_x =
                        (x - metrics.strip_start_x + self.state.tab_drag.scroll_offset).max(0.0);

                    let pinned_total_w =
                        pinned_count as f32 * crate::ui::components::tab_bar::PINNED_TAB_W;
                    let target_idx = if rel_x < pinned_total_w && pinned_count > 0 {
                        ((rel_x / crate::ui::components::tab_bar::PINNED_TAB_W).floor() as usize)
                            .min(pinned_count - 1)
                    } else {
                        let unpinned_x = (rel_x - pinned_total_w).max(0.0);
                        let idx = pinned_count
                            + (unpinned_x / metrics.tab_w.max(1.0)).floor() as usize;
                        idx.min(tab_count - 1)
                    };

                    self.state.tab_drag.drop_target_index = Some(target_idx);

                    // Live reorder with smooth neighbor slot-shift animation
                    if let Some(dragged_idx) = self.state.tab_drag.dragged_index {
                        let can_reorder = {
                            let nav = self.state.navigation.read(cx);
                            let src_pinned = nav
                                .tabs
                                .tabs
                                .get(dragged_idx)
                                .map(|t| t.pinned)
                                .unwrap_or(false);
                            let dst_pinned = nav
                                .tabs
                                .tabs
                                .get(target_idx)
                                .map(|t| t.pinned)
                                .unwrap_or(false);
                            src_pinned == dst_pinned && dragged_idx != target_idx
                        };
                        if can_reorder {
                            let slot_w = if dragged_idx < pinned_count {
                                crate::ui::components::tab_bar::PINNED_TAB_W
                            } else {
                                metrics.tab_w
                            };
                            self.state.navigation.update(cx, |nav, _cx| {
                                nav.tabs.reorder_tab(dragged_idx, target_idx);
                            });
                            self.record_slot_swap_animation(
                                dragged_idx,
                                target_idx,
                                slot_w,
                                tab_count,
                            );
                            self.state.tab_drag.dragged_index = Some(target_idx);
                            self.save_session(cx);
                        }
                    }
                }
            }
        }
        cx.notify();
    }

    /// Calculate the drop index based on mouse x position.
    pub fn calculate_drop_index(&self, mouse_x: f32, tab_count: usize) -> Option<usize> {
        if tab_count == 0 {
            return None;
        }
        let tab_start_x = 40.0;
        let tab_width = 150.0;
        let relative_x = (mouse_x - tab_start_x + self.state.tab_drag.scroll_offset).max(0.0);
        let index = (relative_x / tab_width) as usize;
        Some(index.min(tab_count - 1))
    }

    /// Complete tab drag (drop):
    /// 1. If hovering over another open `files-rs` window's tab bar (`cross_window_target`),
    ///    docks the tab into that window at `insert_index` (and closes this window if it was the last tab).
    /// 2. Else if dragged outside (`is_dragging_out`) and `tab_count > 1`, detaches the tab into a new window
    ///    at `(screen_x, screen_y)`.
    /// 3. Else if dragged outside and `tab_count == 1`, moves this window to `(screen_x, screen_y)`.
    pub fn end_tab_drag(&mut self, _drop_index: Option<usize>, cx: &mut Context<Self>) {
        if self.state.tab_drag.drag_active
            && let Some(dragged_idx) = self.state.tab_drag.dragged_index {
                if let Some(cross_target) = self.state.tab_drag.cross_window_target.take() {
                    // Dock tab into the target window!
                    self.dock_tab_into_cross_target(dragged_idx, cross_target, None, cx);
                } else if self.state.tab_drag.is_dragging_out {
                    let tab_count = self.state.navigation.read(cx).tabs.tabs.len();
                    let screen_pos = (
                        self.state.tab_drag.screen_x,
                        self.state.tab_drag.screen_y,
                    );
                    if tab_count > 1 {
                        self.move_tab_to_new_window(dragged_idx, Some(screen_pos), cx);
                    } else {
                        // Single tab dragged outside: move the current window to the dropped screen position
                        crate::ui::components::tab_interactions::move_hwnd_to_screen_pos(
                            self.state.window_hwnd,
                            (screen_pos.0 - 100.0).max(0.0),
                            (screen_pos.1 - 16.0).max(0.0),
                            self.state.last_scale_factor,
                        );
                    }
                } else if let Some(target_idx) = self.state.tab_drag.drop_target_index
                    && dragged_idx != target_idx {
                        self.state.navigation.update(cx, |nav, _cx| {
                            nav.tabs.reorder_tab(dragged_idx, target_idx);
                        });
                        self.save_session(cx);
                    }
            }
        self.clear_external_drop_preview_on_target(cx);
        self.state.tab_drag.clear_drag_only();
        cx.notify();
    }

    /// Move tab at `index` into a brand-new window (preserving its full `TabState`).
    pub fn move_tab_to_new_window(
        &mut self,
        index: usize,
        screen_origin: Option<(f32, f32)>,
        cx: &mut Context<Self>,
    ) {
        let tab_count = self.state.navigation.read(cx).tabs.tabs.len();
        if tab_count <= 1 {
            return;
        }
        let taken = self
            .state
            .navigation
            .update(cx, |nav, _cx| nav.tabs.take_tab(index));
        if let Some(tab) = taken {
            self.clamp_scroll_offset(cx);
            self.ensure_active_tab_visible(cx);
            self.save_session(cx);
            self.sync_active_tab_to_views(cx);
            self.open_tab_state_in_new_window(tab, screen_origin, cx);
            cx.notify();
        }
    }

    /// Move tab at `tab_index` into an existing open `AppWindow` (`target_window_id`).
    pub fn move_tab_to_existing_window(
        &mut self,
        tab_index: usize,
        target_window_id: u64,
        insert_index: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target_info =
            crate::ui::components::tab_interactions::WindowTabRegistry::other_windows(
                self.state.window_id,
            )
            .into_iter()
            .find(|w| w.window_id == target_window_id);
        if let Some(info) = target_info {
            let cross = crate::ui::components::tab_interactions::CrossWindowTabTarget {
                target_window_id: info.window_id,
                target_weak: info.weak_view,
                target_hwnd: info.hwnd,
                insert_index: insert_index.unwrap_or(info.tab_count),
                local_x: 0.0,
                target_window_title: info.active_tab_title,
            };
            self.dock_tab_into_cross_target(tab_index, cross, Some(window), cx);
        }
    }

    /// Internal helper to transfer `tab_index` from `self` into `cross_target`.
    pub(super) fn dock_tab_into_cross_target(
        &mut self,
        tab_index: usize,
        cross_target: crate::ui::components::tab_interactions::CrossWindowTabTarget,
        window_opt: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        let taken = self
            .state
            .navigation
            .update(cx, |nav, _cx| nav.tabs.take_tab(tab_index));
        if let Some(tab) = taken {
            let insert_idx = cross_target.insert_index;
            let docked_ok = cross_target
                .target_weak
                .update(cx, |target_win, tcx| {
                    target_win.accept_docked_tab(tab, Some(insert_idx), tcx);
                })
                .is_ok();
            if docked_ok {
                crate::ui::components::tab_interactions::activate_hwnd(cross_target.target_hwnd);
            }

            let remaining = self.state.navigation.read(cx).tabs.tabs.len();
            if remaining == 0 {
                crate::ui::components::tab_interactions::WindowTabRegistry::unregister(
                    self.state.window_id,
                );
                self.stop_all_file_watchers();
                if let Some(win) = window_opt {
                    win.remove_window();
                } else {
                    #[cfg(windows)]
                    if self.state.window_hwnd != 0 {
                        use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
                        use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
                        unsafe {
                            let _ = PostMessageW(
                                Some(HWND(self.state.window_hwnd as *mut _)),
                                WM_CLOSE,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    }
                }
            } else {
                self.clamp_scroll_offset(cx);
                self.ensure_active_tab_visible(cx);
                self.save_session(cx);
                self.sync_active_tab_to_views(cx);
                cx.notify();
            }
        }
    }

    /// Receive a `TabState` docked from another `AppWindow` at `insert_index`.
    pub fn accept_docked_tab(
        &mut self,
        tab: crate::core::navigation_manager::TabState,
        insert_index: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        self.state.tab_drag.external_drop_preview = None;
        let new_idx = self.state.navigation.update(cx, |nav, _cx| {
            let idx = insert_index.unwrap_or(nav.tabs.tabs.len());
            nav.tabs.insert_tab_at(idx, tab)
        });
        self.state.tab_drag.new_tab_anim = Some((new_idx, 0.0));
        self.ensure_active_tab_visible(cx);
        self.load_tab_thumbnails(cx);
        self.save_session(cx);
        self.sync_active_tab_to_views(cx);
        cx.notify();
    }

    /// Cancel tab drag (restores tab to `initial_index` if it was live-reordered during the drag).
    pub fn cancel_tab_drag(&mut self, cx: &mut Context<Self>) {
        if let (Some(cur_idx), Some(init_idx)) = (
            self.state.tab_drag.dragged_index,
            self.state.tab_drag.initial_index,
        )
            && cur_idx != init_idx {
                self.state.navigation.update(cx, |nav, _cx| {
                    nav.tabs.reorder_tab(cur_idx, init_idx);
                });
                self.save_session(cx);
            }
        self.clear_external_drop_preview_on_target(cx);
        self.state.tab_drag.clear_drag_only();
        cx.notify();
    }

    /// Smoothly scroll the tab bar by `delta` pixels (positive = right, negative = left).
    pub fn scroll_tab_bar_by(&mut self, delta: f32, cx: &mut Context<Self>) {
        let win_w = f32::from(self.state.last_window_size.width).max(800.0);
        let (tab_count, pinned_count) = {
            let nav = self.state.navigation.read(cx);
            (
                nav.tabs.tabs.len(),
                nav.tabs.tabs.iter().filter(|t| t.pinned).count(),
            )
        };
        let metrics = crate::ui::components::tab_bar::compute_strip_metrics(
            win_w,
            tab_count,
            pinned_count,
        );
        if !metrics.tabs_overflow {
            self.state.tab_drag.scroll_target = 0.0;
            self.state.tab_drag.scroll_offset = 0.0;
        } else {
            self.state.tab_drag.scroll_target =
                (self.state.tab_drag.scroll_target + delta).clamp(0.0, metrics.max_scroll);
        }
        cx.notify();
    }

    /// Scroll the tab bar left by ~1.5 tab widths (smoothly interpolated).
    pub fn scroll_tab_bar_left(&mut self, cx: &mut Context<Self>) {
        self.scroll_tab_bar_by(-180.0, cx);
    }

    /// Scroll the tab bar right by ~1.5 tab widths (smoothly interpolated).
    pub fn scroll_tab_bar_right(&mut self, cx: &mut Context<Self>) {
        self.scroll_tab_bar_by(180.0, cx);
    }

    /// Ensure the active tab is smoothly scrolled into the visible tab strip viewport.
    pub fn ensure_active_tab_visible(&mut self, cx: &mut Context<Self>) {
        let win_w = f32::from(self.state.last_window_size.width).max(800.0);
        let (tab_count, pinned_count, active_idx) = {
            let nav = self.state.navigation.read(cx);
            (
                nav.tabs.tabs.len(),
                nav.tabs.tabs.iter().filter(|t| t.pinned).count(),
                nav.tabs.active_tab_index,
            )
        };
        let metrics = crate::ui::components::tab_bar::compute_strip_metrics(
            win_w,
            tab_count,
            pinned_count,
        );
        if !metrics.tabs_overflow {
            self.state.tab_drag.scroll_target = 0.0;
            self.state.tab_drag.scroll_offset = 0.0;
            return;
        }
        let (tab_left, this_w) = crate::ui::components::tab_bar::tab_slot_x_and_width(
            active_idx,
            pinned_count,
            metrics.tab_w,
        );
        let tab_right = tab_left + this_w;

        let cur = self.state.tab_drag.scroll_target;
        if tab_left < cur {
            self.state.tab_drag.scroll_target = tab_left.max(0.0);
        } else if tab_right > cur + metrics.strip_viewport_w {
            self.state.tab_drag.scroll_target =
                (tab_right - metrics.strip_viewport_w).clamp(0.0, metrics.max_scroll);
        } else {
            self.state.tab_drag.scroll_target = cur.clamp(0.0, metrics.max_scroll);
        }
    }

    /// Clamp scroll_target and scroll_offset: reset to 0 if tabs no longer overflow,
    /// otherwise clamp so we don't scroll past the end.
    pub(super) fn clamp_scroll_offset(&mut self, cx: &mut Context<Self>) {
        let win_w = f32::from(self.state.last_window_size.width).max(800.0);
        let (tab_count, pinned_count) = {
            let nav = self.state.navigation.read(cx);
            (
                nav.tabs.tabs.len(),
                nav.tabs.tabs.iter().filter(|t| t.pinned).count(),
            )
        };
        let metrics = crate::ui::components::tab_bar::compute_strip_metrics(
            win_w,
            tab_count,
            pinned_count,
        );
        if !metrics.tabs_overflow {
            self.state.tab_drag.scroll_target = 0.0;
            self.state.tab_drag.scroll_offset = 0.0;
        } else {
            self.state.tab_drag.scroll_target =
                self.state.tab_drag.scroll_target.clamp(0.0, metrics.max_scroll);
            self.state.tab_drag.scroll_offset =
                self.state.tab_drag.scroll_offset.clamp(0.0, metrics.max_scroll);
        }
    }

    /// Close all tabs except the specified one (and pinned tabs).
    pub fn close_other_tabs(&mut self, keep_index: usize, cx: &mut Context<Self>) {
        let tab_count = self.state.navigation.read(cx).tabs.tabs.len();
        self.state.navigation.update(cx, |nav, _cx| {
            for i in (0..tab_count).rev() {
                if i != keep_index && !nav.tabs.tabs.get(i).map(|t| t.pinned).unwrap_or(false) {
                    nav.tabs.close_tab(i);
                }
            }
        });
        self.save_session(cx);
        self.clamp_scroll_offset(cx);
        self.ensure_active_tab_visible(cx);
        self.sync_active_tab_to_views(cx);
        cx.notify();
    }

    /// Close all unpinned tabs to the left of `from_index` (Files-community "Close tabs to the left").
    pub fn close_tabs_to_left(&mut self, from_index: usize, cx: &mut Context<Self>) {
        self.state.navigation.update(cx, |nav, _cx| {
            for i in (0..from_index).rev() {
                if !nav.tabs.tabs.get(i).map(|t| t.pinned).unwrap_or(false) {
                    nav.tabs.close_tab(i);
                }
            }
        });
        self.save_session(cx);
        self.clamp_scroll_offset(cx);
        self.ensure_active_tab_visible(cx);
        self.sync_active_tab_to_views(cx);
        cx.notify();
    }

    /// Close all tabs to the right of the specified one.
    pub fn close_tabs_to_right(&mut self, from_index: usize, cx: &mut Context<Self>) {
        let tab_count = self.state.navigation.read(cx).tabs.tabs.len();
        self.state.navigation.update(cx, |nav, _cx| {
            for i in (from_index + 1..tab_count).rev() {
                if !nav.tabs.tabs.get(i).map(|t| t.pinned).unwrap_or(false) {
                    nav.tabs.close_tab(i);
                }
            }
        });
        self.save_session(cx);
        self.clamp_scroll_offset(cx);
        self.ensure_active_tab_visible(cx);
        self.sync_active_tab_to_views(cx);
        cx.notify();
    }

    /// Duplicate the specified tab immediately to its right.
    pub fn duplicate_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        let tab = self.state.navigation.read(cx).tabs.tabs.get(index).cloned();
        if let Some(mut dup_tab) = tab {
            dup_tab.pinned = false;
            let new_idx = self.state.navigation.update(cx, |nav, _cx| {
                nav.tabs.insert_tab_at(index + 1, dup_tab)
            });
            self.state.tab_drag.new_tab_anim = Some((new_idx, 0.0));
            self.ensure_active_tab_visible(cx);
            self.save_session(cx);
            self.sync_active_tab_to_views(cx);
            cx.notify();
        }
    }

    /// Toggle pin state on the specified tab (pinned tabs stay compact on the left).
    pub fn pin_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        self.state.navigation.update(cx, |nav, _cx| {
            nav.tabs.toggle_pin_tab(index);
        });
        self.clamp_scroll_offset(cx);
        self.ensure_active_tab_visible(cx);
        self.save_session(cx);
        cx.notify();
    }

}
