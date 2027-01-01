use crate::app_state::{AppState, AppWindow};
use crate::config::config::ViewMode;
use crate::core::navigation_manager::PaneFocus;
use crate::core::navigation_service::NavigationService;
use crate::core::path_util::FilesPath;
use crate::domain::git_service::GitService;
use crate::storage::storage::FileType;
use crate::ui::components::dialogs::DialogType;
use gpui::*;

use crate::platform::recycle_bin_service::RecycleBinService;

type EnrichedMetadataRow = (
    usize,
    FilesPath,
    u64,
    Option<std::time::SystemTime>,
    Option<std::time::SystemTime>,
    bool,
    bool,
    crate::platform::cloud_filter_service::CloudSyncStatus,
);

#[inline]
fn items_match_snapshot(
    a: &[crate::domain::metadata::FileItem],
    b: &[crate::domain::metadata::FileItem],
) -> bool {
    a.len() == b.len()
        && a.iter().zip(b.iter()).all(|(x, y)| {
            x.path == y.path
                && x.file_type == y.file_type
                && x.size == y.size
                && x.modified == y.modified
                && x.is_hidden == y.is_hidden
                && x.is_system == y.is_system
                && x.cloud_status == y.cloud_status
        })
}

fn apply_enriched_batch_to_view(
    view: &mut crate::ui::views::main_view::MainViewState,
    file_items: &Entity<crate::ui::views::main_view::FileItems>,
    target_dir: &FilesPath,
    enriched: Vec<EnrichedMetadataRow>,
    cx: &mut Context<AppWindow>,
) {
    if view.primary_path != *target_dir {
        return;
    }
    let is_tree = matches!(view.view_mode, ViewMode::Tree);
    let mut fallback_pos: Option<std::collections::HashMap<FilesPath, usize>> = None;

    for (idx, p_match, size, modified, created, is_hidden, is_system, cloud_status) in enriched {
        if let Some(top_it) = view.tree_top_items.get_mut(idx)
            && top_it.path == p_match {
                top_it.size = size;
                top_it.modified = modified;
                top_it.created = created;
                top_it.is_hidden = is_hidden;
                top_it.is_system = is_system;
                top_it.cloud_status = cloud_status;
            }
        if is_tree {
            continue;
        }
        if let Some(item) = view.items.get_mut(idx)
            && item.path == p_match {
                item.size = size;
                item.modified = modified;
                item.created = created;
                item.is_hidden = is_hidden;
                item.is_system = is_system;
                item.cloud_status = cloud_status;
                continue;
            }
        let pos_map = fallback_pos.get_or_insert_with(|| {
            view.items
                .iter()
                .enumerate()
                .map(|(i, it)| (it.path.clone(), i))
                .collect()
        });
        if let Some(&mapped_idx) = pos_map.get(&p_match)
            && let Some(item) = view.items.get_mut(mapped_idx) {
                item.size = size;
                item.modified = modified;
                item.created = created;
                item.is_hidden = is_hidden;
                item.is_system = is_system;
                item.cloud_status = cloud_status;
            }
    }

    if is_tree {
        view.rebuild_tree_items();
    } else {
        view.bump_items_revision();
    }
    let updated_items = view.items.clone();
    file_items.update(cx, |m, _| {
        m.items = updated_items;
    });
}

/// Dedicated persistent 2-thread worker pool for Phase 1 directory listings so fast folder
/// enumeration never queues behind GPUI's `background_executor()` tasks or calls `CreateThread`.
fn spawn_fast_list_job<F: FnOnce() + Send + 'static>(job: F) {
    type Job = Box<dyn FnOnce() + Send + 'static>;
    static TX: std::sync::OnceLock<std::sync::mpsc::Sender<Job>> = std::sync::OnceLock::new();
    let tx = TX.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<Job>();
        let rx = std::sync::Arc::new(parking_lot::Mutex::new(rx));
        for i in 0..2 {
            let rx_clone = rx.clone();
            let _ = std::thread::Builder::new()
                .name(format!("files-fast-list-{i}"))
                .spawn(move || {
                    loop {
                        let next = rx_clone.lock().recv();
                        match next {
                            Ok(f) => f(),
                            Err(_) => break,
                        }
                    }
                });
        }
        tx
    });
    let _ = tx.send(Box::new(job));
}

impl AppWindow {
    /// Asynchronously populate Miller-column caches (Column 1 & Column 3) off the UI thread.
    pub fn schedule_columns_caches_refresh(&mut self, cx: &mut Context<Self>) {
        self.schedule_columns_caches_for_pane(false, cx);
        if self.state.main_view.pane_type == crate::ui::views::main_view::PaneType::Dual {
            self.schedule_columns_caches_for_pane(true, cx);
        }
    }

    fn schedule_columns_caches_for_pane(&mut self, is_secondary: bool, cx: &mut Context<Self>) {
        let (
            primary_path,
            parent,
            sel_folder,
            need_col1,
            need_col3,
            show_dot,
            show_hidden,
        ) = {
            let view = if is_secondary {
                &mut self.state.secondary_view
            } else {
                &mut self.state.main_view
            };
            if !matches!(view.view_mode, ViewMode::Columns) {
                return;
            }
            let parent = view.primary_path.parent();
            let sel_folder = view.selected_columns_folder();
            let need_col1 = view.col1_siblings_for != parent;
            let need_col3 = view.col3_children_for != sel_folder;
            if !need_col1 && !need_col3 {
                return;
            }
            // Mark keys as claimed immediately so subsequent render frames do not re-spawn.
            view.col1_siblings_for = parent.clone();
            view.col3_children_for = sel_folder.clone();
            (
                view.primary_path.clone(),
                parent,
                sel_folder,
                need_col1,
                need_col3,
                view.show_dot_files,
                view.show_hidden_files,
            )
        };

        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let snap_primary = primary_path.clone();
        let snap_sel = sel_folder.clone();
        cx.foreground_executor()
            .spawn(async move {
                let (col1, col3) = async_cx
                    .background_executor()
                    .spawn(async move {
                        let c1 = if need_col1 {
                            Some(
                                crate::ui::views::main_view::MainViewState::compute_col1_siblings(
                                    &primary_path,
                                    parent.as_ref(),
                                    show_dot,
                                    show_hidden,
                                ),
                            )
                        } else {
                            None
                        };
                        let c3 = if need_col3 {
                            Some(
                                crate::ui::views::main_view::MainViewState::compute_col3_children(
                                    sel_folder.as_ref(),
                                    show_dot,
                                    show_hidden,
                                ),
                            )
                        } else {
                            None
                        };
                        (c1, c3)
                    })
                    .await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    let view = if is_secondary {
                        &mut this.state.secondary_view
                    } else {
                        &mut this.state.main_view
                    };
                    if let Some(c1) = col1
                        && view.primary_path == snap_primary {
                            view.col1_siblings = c1;
                        }
                    if let Some(c3) = col3
                        && view.primary_path == snap_primary
                            && view.selected_columns_folder() == snap_sel
                        {
                            view.col3_children = c3;
                        }
                    cx.notify();
                });
            })
            .detach();
    }

    /// Navigate the currently active pane (Primary or Secondary in Dual-Pane mode).
    pub fn navigate(&mut self, path: FilesPath, cx: &mut Context<Self>) {
        let pane_focus = self.state.active_pane_focus();
        self.navigate_pane(path, pane_focus, cx);
    }

    /// Navigate a specific pane (`PaneFocus::Primary` or `PaneFocus::Secondary`) independently.
    pub fn navigate_pane(
        &mut self,
        path: FilesPath,
        pane_focus: PaneFocus,
        cx: &mut Context<Self>,
    ) {
        self.commit_rename_if_active(cx);
        let is_secondary = pane_focus == PaneFocus::Secondary
            && self.state.main_view.pane_type == crate::ui::views::main_view::PaneType::Dual;

        let current_pane_path = if is_secondary {
            self.state.secondary_view.primary_path.clone()
        } else {
            self.state.main_view.primary_path.clone()
        };

        let same_path_refresh = path == current_pane_path;
        if !same_path_refresh
            && self.state.terminal_drawer_open
            && let Some(ref mut pty) = self.state.pty_session
        {
            let _ = pty.cd_to(path.as_path());
        }

        let cancel_token = if is_secondary {
            if !same_path_refresh {
                self.state.secondary_view.filter_text.clear();
                self.state.secondary_view.show_filter_bar = false;
                self.state.secondary_view.reflow_anim =
                    crate::ui::views::main_view::ReflowAnimState::new();
                self.state.secondary_view.selected_indices.clear();
                self.state.secondary_view.selection_anchor_index = None;
                self.state.secondary_view.last_clicked_index = None;
                self.state.secondary_view.renaming_index = None;
                self.state.secondary_view.bouncy_scroll.set_immediate_offset(0.0);
                self.state
                    .secondary_view
                    .uniform_list_scroll_handle
                    .0
                    .borrow()
                    .base_handle
                    .set_offset(point(px(0.0), px(0.0)));
            }
            // Same-path reloads come from the file watcher; resetting the guard would cancel
            // in-flight metadata/thumbnail batches and leave a slow-disk folder looking stuck.
            if same_path_refresh {
                self.state.nav_cancel_guard_secondary.token()
            } else {
                self.state.nav_cancel_guard_secondary.reset()
            }
        } else {
            if !same_path_refresh {
                if self.has_active_search_or_filter() {
                    self.reset_search_and_filter_state(false, cx);
                }
                self.state.main_view.reflow_anim =
                    crate::ui::views::main_view::ReflowAnimState::new();
                self.state.main_view.selected_indices.clear();
                self.state.main_view.selection_anchor_index = None;
                self.state.main_view.last_clicked_index = None;
                self.state.main_view.renaming_index = None;
                self.state.main_view.bouncy_scroll.set_immediate_offset(0.0);
                self.state.main_view.side_pane_bouncy_scroll.set_immediate_offset(0.0);
                self.state.main_view.side_pane_scroll_handle.set_offset(gpui::point(px(0.0), px(0.0)));
                self.state
                    .main_view
                    .uniform_list_scroll_handle
                    .0
                    .borrow()
                    .base_handle
                    .set_offset(point(px(0.0), px(0.0)));
            }
            // Same-path reloads come from the file watcher; keep the current generation.
            if same_path_refresh {
                self.state.nav_cancel_guard.token()
            } else {
                self.state.nav_cancel_guard.reset()
            }
        };

        let path_str = path.to_string_lossy().into_owned();
        let is_home = path_str.is_empty() || path_str == "Home";
        self.state.pane_view_mut(pane_focus).branch_view_active = false;
        let is_recycle_bin = path_str == "shell:RecycleBinFolder"
            || path_str.eq_ignore_ascii_case("RecycleBin")
            || path_str.eq_ignore_ascii_case("Recycle Bin");
        let resolved_target = if is_home {
            crate::ui::views::main_view::ViewTarget::Home
        } else if is_recycle_bin {
            crate::ui::views::main_view::ViewTarget::RecycleBin
        } else {
            crate::ui::views::main_view::ViewTarget::Directory(path.clone())
        };

        // Update navigation history on the active tab for the target pane
        let tab_target = resolved_target.clone();
        self.state.navigation.update(cx, |nav, _cx| {
        if is_secondary {
                nav.tabs.active_tab_mut().navigate_secondary(path.clone());
            } else {
                let tab = nav.tabs.active_tab_mut();
                tab.navigate(path.clone());
                tab.target = tab_target;
            }
        });

        if is_secondary {
            self.state.secondary_view.primary_path = path.clone();
            self.state.main_view.secondary_path = Some(path.clone());
        } else {
            self.state.main_view.primary_path = path.clone();
        }

        // If the navigated pane is the currently focused pane, sync nav_bar, sidebar, and status_bar
        let is_focused_pane = self.state.active_pane_focus() == pane_focus
            || (!is_secondary && self.state.main_view.pane_type == crate::ui::views::main_view::PaneType::Single);
        if is_focused_pane {
            self.state.nav_bar.update_path(path.clone());
            self.state.sidebar.set_active(&path);
            if !same_path_refresh {
                self.state.status_bar.sync(0, 0, 0);
                self.state.status_bar.show_git_actions = false;
                self.state.status_bar.git_branch = None;
            }
        }
        cx.notify();

        let path_raw = path.as_path().to_string_lossy().into_owned();
        if crate::storage::remote_vfs::is_remote_uri(&path_raw) {
            self.stop_file_watcher(is_secondary);
            let target_view = self.state.pane_view_mut(pane_focus);
            target_view.target = crate::ui::views::main_view::ViewTarget::Directory(path.clone());
            target_view.primary_path = path.clone();
            target_view.loading = true;
            let weak = cx.weak_entity();
            let mut async_cx = cx.to_async();
            let cancel_tok = cancel_token.clone();
            let bg = cx.background_executor().spawn(async move {
                let parsed = crate::storage::remote_vfs::parse_remote_uri(&path_raw)?;
                crate::storage::remote_vfs::list_remote_dir(&parsed)
            });
            cx.foreground_executor()
                .spawn(async move {
                    let res = bg.await;
                    if cancel_tok.is_cancelled() {
                        return;
                    }
                    let _ = weak.update(&mut async_cx, |this, cx| {
                        match res {
                            Ok(entries) => {
                                let items: Vec<crate::domain::metadata::FileItem> = entries
                                    .into_iter()
                                    .map(|e| crate::domain::metadata::FileItem {
                                        name: e.name,
                                        path: FilesPath::from(std::path::PathBuf::from(e.uri)),
                                        file_type: if e.is_dir {
                                            crate::storage::storage::FileType::Directory
                                        } else {
                                            crate::storage::storage::FileType::File
                                        },
                                        size: e.size,
                                        is_hidden: false,
                                        is_system: false,
                                        modified: None,
                                        created: None,
                                        tags: Vec::new(),
                                        cloud_status: Default::default(),
                                    })
                                    .collect();
                                let tv = this.state.pane_view_mut(pane_focus);
                                tv.items = items.clone();
                                tv.loading = false;
                                tv.bump_items_revision();
                                this.state.pane_file_items(pane_focus).update(cx, |m, _| {
                                    m.items = items;
                                    m.selected_indices.clear();
                                });
                            }
                            Err(err) => {
                                this.state.pane_view_mut(pane_focus).loading = false;
                                this.state.status_center.push_notification(
                                    "Remote VFS Error",
                                    err.to_string(),
                                    crate::ui::components::status_center::NotificationSeverity::Error,
                                    None,
                                );
                            }
                        }
                        cx.notify();
                    });
                })
                .detach();
            return;
        }

        let maybe_archive = !is_home
            && !is_recycle_bin
            && crate::storage::archive_service::ArchiveService::has_archive_ancestor(
                path.as_path(),
            );
        let is_virtual_location = is_home || is_recycle_bin || maybe_archive;

        // Start watching this folder asynchronously off the UI thread
        if !is_virtual_location {
        if is_secondary {
                if !same_path_refresh || self.file_watcher_secondary.is_none() {
                    self.start_file_watcher_async(
                        path.clone(),
                        true,
                        cancel_token.clone(),
                        cx,
                    );
                }
            } else if !same_path_refresh || self.file_watcher.is_none() {
                self.start_file_watcher_async(
                    path.clone(),
                    false,
                    cancel_token.clone(),
                    cx,
                );
            }
        } else {
            self.stop_file_watcher(is_secondary);
        }

        let active_tab = self.state.navigation.read(cx).tabs.active_tab().clone();
        let settings_model = self.state.settings.read(cx);
        let is_view_locked = settings_model.config().is_folder_view_locked(&path);
        let prefs = settings_model.config().get_folder_preferences(&path);
        let app_prefs = settings_model.config().preferences.clone();
        let calc_folder_sizes = settings_model.config().view.calculate_folder_sizes;

        {
            let target_view = if is_secondary {
                &mut self.state.secondary_view
            } else {
                &mut self.state.main_view
            };

            target_view.view_lock_enabled = is_view_locked;
            if is_view_locked {
                target_view.view_mode = prefs.view_mode;
                target_view.zoom_level = prefs.zoom_level;
            } else {
                target_view.view_mode = active_tab.view_mode;
                target_view.zoom_level =
                    active_tab.get_zoom_for_view(active_tab.view_mode);
            }

            if !same_path_refresh || target_view.items.is_empty() {
                target_view.sort.column = prefs.sort_by.clone();
                target_view.sort.ascending = prefs.sort_ascending;
                target_view.sort.folders_first = prefs.folder_on_top;
                target_view.sort.files_first = prefs.files_first;
                target_view.group_by = prefs.group_by;
                target_view.group_ascending = prefs.group_ascending;
                if !same_path_refresh {
                    target_view.collapsed_groups.clear();
                } else {
                    target_view.bump_items_revision();
                }
            }

            if !same_path_refresh {
                target_view.folder_background =
                    crate::ui::views::main_view::FolderBackground::default();
                target_view.reset_tree_for_navigation();
            }

            target_view.show_dot_files = app_prefs.show_dot_files;
            target_view.show_hidden_files = app_prefs.show_hidden_files;
            target_view.show_extensions = app_prefs.show_file_extensions;
            target_view.show_system_files = app_prefs.show_system_files;
        }

        tracing::info!(
            "Navigating {:?} pane to {:?}, using view mode: {:?}",
            pane_focus,
            path,
            prefs.view_mode
        );

        // Switch to Home, Recycle Bin, or Directory target and persist session
        if !is_secondary {
            match resolved_target {
                crate::ui::views::main_view::ViewTarget::Home => {
                    self.state.main_view.target = crate::ui::views::main_view::ViewTarget::Home;
                    self.refresh_home_tags_cache(cx);
                    self.refresh_drives_async(cx);
                }
                crate::ui::views::main_view::ViewTarget::RecycleBin => {
                    self.state.main_view.target =
                        crate::ui::views::main_view::ViewTarget::RecycleBin;
                    self.state.main_view.selected_indices.clear();
                    let rb_weak = cx.weak_entity();
                    let mut rb_cx = cx.to_async();
                    let rb_token = cancel_token.clone();
                    let bg = cx.background_executor().spawn(async move {
                        let service = RecycleBinService::new();
                        service.list_contents_sync().unwrap_or_default()
                    });
                    cx.foreground_executor()
                        .spawn(async move {
                            let items = bg.await;
                            if rb_token.is_cancelled() {
                                return;
                            }
                            rb_weak
                                .update(&mut rb_cx, |this, cx| {
                                    if matches!(
                                        this.state.main_view.target,
                                        crate::ui::views::main_view::ViewTarget::RecycleBin
                                    ) {
                                        this.state.main_view.recycle_bin_items = items;
                                        cx.notify();
                                    }
                                })
                                .ok();
                        })
                        .detach();
                }
                dir_target => {
                    self.state.main_view.target = dir_target;
                }
            }
        } else if is_home {
            self.state.secondary_view.target = crate::ui::views::main_view::ViewTarget::Home;
            self.refresh_home_tags_cache(cx);
            self.state.secondary_view.home_tags_cache =
                self.state.main_view.home_tags_cache.clone();
        } else if is_recycle_bin {
            self.state.secondary_view.target =
                crate::ui::views::main_view::ViewTarget::RecycleBin;
            self.state.secondary_view.selected_indices.clear();
            let rb_weak = cx.weak_entity();
            let mut rb_cx = cx.to_async();
            let rb_token = cancel_token.clone();
            let bg = cx.background_executor().spawn(async move {
                let service = RecycleBinService::new();
                service.list_contents_sync().unwrap_or_default()
            });
            cx.foreground_executor()
                .spawn(async move {
                    let items = bg.await;
                    if rb_token.is_cancelled() {
                        return;
                    }
                    rb_weak
                        .update(&mut rb_cx, |this, cx| {
                            if matches!(
                                this.state.secondary_view.target,
                                crate::ui::views::main_view::ViewTarget::RecycleBin
                            ) {
                                this.state.secondary_view.recycle_bin_items = items;
                                cx.notify();
                            }
                        })
                        .ok();
                })
                .detach();
        } else {
            self.state.secondary_view.target =
                crate::ui::views::main_view::ViewTarget::Directory(path.clone());
        }

        self.save_session(cx);
        self.save_session_path(cx);

        // Stale-while-revalidate: if we have a recent directory snapshot in RAM (checking pinned
        // open-tab snapshots first), paint it immediately (< 0.5ms) so tab switching never stalls.
        let mut used_snapshot = false;
        if !is_home && !is_recycle_bin && !same_path_refresh {
            if let Some(snap) = self.state.get_dir_snapshot(&path) {
                used_snapshot = true;
                let snap_len = snap.items.len();
                let folder_count = snap
                    .items
                    .iter()
                    .filter(|i| matches!(i.file_type, FileType::Directory))
                    .count();
                let file_count = snap_len - folder_count;
                let file_items = if is_secondary {
                    self.state.secondary_file_items.clone()
                } else {
                    self.state.file_items.clone()
                };
                {
                    let view = if is_secondary {
                        &mut self.state.secondary_view
                    } else {
                        &mut self.state.main_view
                    };
                    if matches!(view.view_mode, crate::config::config::ViewMode::Tree) {
                        view.tree_top_items = snap.items.clone();
                        view.items = snap.items;
                        view.rebuild_tree_items();
                    } else {
                        view.tree_top_items.clear();
                        view.tree_depths.clear();
                        view.items = snap.items;
                        view.bump_items_revision();
                    }
                    view.folder_background = snap.folder_background;
                    let updated_items = view.items.clone();
                    let updated_sel = view.selected_indices.clone();
                    file_items.update(cx, |m, _| {
                        m.items = updated_items;
                        m.selected_indices = updated_sel;
                    });
                }
                if is_focused_pane {
                    self.state.status_bar.sync(snap_len, folder_count, file_count);
                    self.state.status_bar.show_git_actions = snap.git_branch.is_some();
                    self.state.status_bar.git_branch = snap.git_branch;
                }
                self.sync_pane_icon_paths();
                cx.notify();
            } else {
                // Cold cache miss: clear stale items from the previous tab immediately so the UI
                // never appears frozen on the old folder while Phase 1 enumerates disk.
                let file_items = if is_secondary {
                    self.state.secondary_file_items.clone()
                } else {
                    self.state.file_items.clone()
                };
                let view = if is_secondary {
                    &mut self.state.secondary_view
                } else {
                    &mut self.state.main_view
                };
                view.tree_top_items.clear();
                view.tree_depths.clear();
                view.items.clear();
                view.bump_items_revision();
                file_items.update(cx, |m, _| {
                    m.items.clear();
                    m.selected_indices.clear();
                });
                self.sync_pane_icon_paths();
                cx.notify();
            }
        }

        // Virtual non-directory targets (Home / Recycle Bin) do not read disk directories or git repos
        if is_home || is_recycle_bin {
            let (view, file_items) = if is_secondary {
                (
                    &mut self.state.secondary_view,
                    self.state.secondary_file_items.clone(),
                )
            } else {
                (&mut self.state.main_view, self.state.file_items.clone())
            };
            view.tree_top_items.clear();
            view.items.clear();
            view.tree_depths.clear();
            view.bump_items_revision();
            file_items.update(cx, |m, _| {
                m.items.clear();
                m.selected_indices.clear();
            });
            if is_focused_pane {
                self.state.status_bar.sync(0, 0, 0);
                self.state.status_bar.show_git_actions = false;
                self.state.status_bar.git_branch = None;
            }
            self.sync_pane_icon_paths();
            cx.notify();
            return;
        }

        let path_clone = path.clone();
        let tag_service = self.state.tag_service.clone();
        let mut async_cx = cx.to_async();
        let this_weak = cx.weak_entity();
        cx.foreground_executor()
            .spawn(async move {
                if cancel_token.is_cancelled() {
                    return;
                }
                // =================================================================
                // PHASE 1: Fast initial listing (on Windows, entry.metadata() reads
                // WIN32_FIND_DATAW directly with zero extra syscalls)
                // =================================================================
                let token_p1 = cancel_token.clone();
                #[cfg_attr(not(windows), allow(unused_variables))]
                let is_cloud_root_p1 =
                    crate::platform::cloud_filter_service::CloudFilterService::is_cloud_provider_path(
                        &path_clone,
                    );
                let (p1_tx, p1_rx) = tokio::sync::oneshot::channel();
                {
                    let p = path_clone.clone();
                    let tag_svc = tag_service.clone();
                    spawn_fast_list_job(move || {
                        let v_arch = if maybe_archive {
                            crate::storage::archive_service::ArchiveService::split_archive_path(
                                p.as_path(),
                            )
                        } else {
                            None
                        };
                        if let Some((arch_path, inner_dir)) = v_arch {
                            match crate::storage::archive_service::ArchiveService::list_virtual_directory(
                                &arch_path,
                                &inner_dir,
                            ) {
                                Ok(v_items) => {
                                    let tags_map = tag_svc.get_all_file_tags_map().unwrap_or_default();
                                    let _ = p1_tx.send((v_items, None, None, false, true, Vec::new(), tags_map));
                                    return;
                                }
                                Err(e) => {
                                    let _ = p1_tx.send((Vec::new(), None, Some(e.to_string()), false, true, Vec::new(), Default::default()));
                                    return;
                                }
                            }
                        }
                        let mut items = Vec::new();
                        let mut needs_phase2: Vec<(usize, FilesPath)> = Vec::new();
                        let mut read_err = None;
                        let mut is_access_denied = false;
                        #[cfg_attr(not(windows), allow(unused_mut))]
                        let mut used_fast_list = false;
                        #[cfg(windows)]
                        {
                            match crate::platform::fast_list::fast_list_directory(
                                p.as_path(),
                                &token_p1,
                            ) {
                                Ok(fast_entries) => {
                                    used_fast_list = true;
                                    items.reserve(fast_entries.len());
                                    for fe in fast_entries {
                                        if token_p1.is_cancelled() {
                                            break;
                                        }
                                        let idx = items.len();
                                        let path = FilesPath::new(p.as_path().join(&fe.name));
                                        let is_hidden = fe.name.starts_with('.')
                                            || (fe.attributes
                                                & windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_HIDDEN.0)
                                                != 0;
                                        let is_system = (fe.attributes
                                            & windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_SYSTEM.0)
                                            != 0;
                                        let size = if matches!(fe.file_type, FileType::Directory) {
                                            crate::storage::folder_size::peek_cached_size(
                                                path.as_path(),
                                            )
                                            .unwrap_or(0)
                                        } else {
                                            fe.size
                                        };
                                        if matches!(fe.file_type, FileType::Symlink) {
                                            needs_phase2.push((idx, path.clone()));
                                        }
                                        let cloud_status = crate::platform::cloud_filter_service::CloudFilterService::status_from_win32_attrs(
                                            fe.attributes,
                                            path.as_path(),
                                            is_cloud_root_p1,
                                        );
                                        items.push(crate::domain::metadata::FileItem {
                                            name: fe.name,
                                            path,
                                            file_type: fe.file_type,
                                            size,
                                            is_hidden,
                                            is_system,
                                            modified: fe.modified,
                                            created: fe.created,
                                            tags: Vec::new(),
                                            cloud_status,
                                        });
                                    }
                                }
                                Err(e)
                                    if matches!(
                                        e.kind(),
                                        std::io::ErrorKind::NotFound
                                            | std::io::ErrorKind::PermissionDenied
                                    ) =>
                                {
                                    used_fast_list = true;
                                    if e.kind() == std::io::ErrorKind::PermissionDenied
                                        || e.raw_os_error() == Some(5)
                                    {
                                        is_access_denied = true;
                                    }
                                    read_err = Some(format!(
                                        "Could not read {}: {}",
                                        p.as_path().display(),
                                        e
                                    ));
                                }
                                Err(_) => {}
                            }
                        }
                        if !used_fast_list {
                            match std::fs::read_dir(p.as_path()) {
                                Ok(rd) => {
                                    for entry in rd.filter_map(|e| e.ok()) {
                                        if token_p1.is_cancelled() {
                                            break;
                                        }
                                        let idx = items.len();
                                        let path = FilesPath::new(entry.path());
                                        let name = entry.file_name().to_string_lossy().into_owned();
                                        let file_type = entry
                                            .file_type()
                                            .map(|t| {
                                                if t.is_symlink() {
                                                    FileType::Symlink
                                                } else if t.is_dir() {
                                                    FileType::Directory
                                                } else {
                                                    FileType::File
                                                }
                                            })
                                            .unwrap_or(FileType::File);

                                        #[cfg_attr(not(windows), allow(unused_mut))]
                                        let mut is_hidden = name.starts_with('.');
                                        #[cfg(windows)]
                                        let (size, modified, created, is_system, cloud_status) = {
                                            if !matches!(file_type, FileType::Symlink)
                                                && let Ok(meta) = entry.metadata()
                                            {
                                                use std::os::windows::fs::MetadataExt;
                                                let sz = if matches!(file_type, FileType::Directory) {
                                                    crate::storage::folder_size::peek_cached_size(
                                                        path.as_path(),
                                                    )
                                                    .unwrap_or(0)
                                                } else {
                                                    meta.len()
                                                };
                                                let mod_t = meta.modified().ok();
                                                let cre_t = meta.created().ok();
                                                let attrs = meta.file_attributes();
                                                is_hidden = is_hidden
                                                    || (attrs
                                                        & windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_HIDDEN.0)
                                                        != 0;
                                                let is_sys = (attrs
                                                    & windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_SYSTEM.0)
                                                    != 0;
                                                let cs = crate::platform::cloud_filter_service::CloudFilterService::status_from_win32_attrs(
                                                    attrs,
                                                    path.as_path(),
                                                    is_cloud_root_p1,
                                                );
                                                (sz, mod_t, cre_t, is_sys, cs)
                                            } else {
                                                needs_phase2.push((idx, path.clone()));
                                                let sz = if matches!(file_type, FileType::Directory) {
                                                    crate::storage::folder_size::peek_cached_size(
                                                        path.as_path(),
                                                    )
                                                    .unwrap_or(0)
                                                } else {
                                                    0
                                                };
                                                (sz, None, None, false, Default::default())
                                            }
                                        };
                                        #[cfg(not(windows))]
                                        let (size, modified, created, is_system, cloud_status) = {
                                            needs_phase2.push((idx, path.clone()));
                                            let sz = if matches!(file_type, FileType::Directory) {
                                                crate::storage::folder_size::peek_cached_size(
                                                    path.as_path(),
                                                )
                                                .unwrap_or(0)
                                            } else {
                                                0
                                            };
                                            (sz, None, None, false, Default::default())
                                        };

                                        items.push(crate::domain::metadata::FileItem {
                                            name,
                                            path,
                                            file_type,
                                            size,
                                            is_hidden,
                                            is_system,
                                            modified,
                                            created,
                                            tags: Vec::new(),
                                            cloud_status,
                                        });
                                    }
                                }
                                Err(e) => {
                                    if e.kind() == std::io::ErrorKind::PermissionDenied
                                        || e.raw_os_error() == Some(5)
                                    {
                                        is_access_denied = true;
                                    }
                                    read_err = Some(format!(
                                        "Could not read {}: {}",
                                        p.as_path().display(),
                                        e
                                    ));
                                }
                            }
                        }
                        let ini = crate::storage::desktop_ini::DesktopIni::load(p.as_path());
                        let tags_map = tag_svc.get_all_file_tags_map().unwrap_or_default();
                        let _ = p1_tx.send((items, ini, read_err, is_access_denied, false, needs_phase2, tags_map));
                    });
                }
                let Ok((fast_items, desktop_ini_opt, read_err, is_access_denied, is_virtual_archive, indexed_paths, all_tags_map)) = p1_rx.await else {
                    return;
                };

                let load_error_for_view = read_err.clone();
                if let Some(err) = read_err {
                    tracing::warn!("{}", err);
                    let mut err_cx = async_cx.clone();
                    let _ = this_weak.update(&mut err_cx, |this, cx| {
                        this.push_toast(
                            err,
                            crate::ui::components::status_center::ToastSeverity::Warning,
                            cx,
                        );
                    });
                }

                if cancel_token.is_cancelled() {
                    return;
                }

                // Show items immediately so the user sees content without delay
                {
                    let p1 = path_clone.clone();
                    this_weak
                        .update(&mut async_cx, |this, cx| {
                            let new_bg = if let Some(desktop_ini) = desktop_ini_opt {
                                let mut fb = crate::ui::views::main_view::FolderBackground::default();
                                fb.image_path = desktop_ini
                                    .background_image
                                    .map(crate::core::path_util::FilesPath::new);
                                if let Some(opacity) = desktop_ini.background_opacity {
                                    fb.opacity = opacity;
                                }
                                fb
                            } else {
                                crate::ui::views::main_view::FolderBackground::default()
                            };

                            let prev_branch = this
                                .state
                                .dir_snapshot_cache
                                .peek(&crate::app_state::snapshot_cache_key(&p1))
                                .and_then(|s| s.git_branch.clone())
                                .or_else(|| {
                                    this.state
                                        .open_tab_snapshots
                                        .get(&crate::app_state::snapshot_cache_key(&p1))
                                        .and_then(|s| s.git_branch.clone())
                                });
                            let is_open_tab = {
                                let p1_key = crate::app_state::snapshot_cache_key(&p1);
                                let nav = this.state.navigation.read(cx);
                                nav.tabs.tabs.iter().any(|t| {
                                    crate::app_state::snapshot_cache_key(&t.path) == p1_key
                                        || t.secondary_pane_path.as_ref().is_some_and(|sp| {
                                            crate::app_state::snapshot_cache_key(sp) == p1_key
                                        })
                                })
                            };
                            this.state.put_dir_snapshot(
                                &p1,
                                crate::app_state::CachedDirSnapshot {
                                    items: fast_items.clone(),
                                    folder_background: new_bg.clone(),
                                    git_branch: prev_branch,
                                },
                                is_open_tab,
                            );

                            let current_items = if is_secondary {
                                &this.state.secondary_view.items
                            } else {
                                &this.state.main_view.items
                            };
                            let unchanged_from_snapshot = used_snapshot
                                && items_match_snapshot(current_items, &fast_items);

                            if !unchanged_from_snapshot {
                                if this.state.settings.read(cx).config().view.auto_size_columns {
                                    let active_v = if is_secondary {
                                        &mut this.state.secondary_view
                                    } else {
                                        &mut this.state.main_view
                                    };
                                    if matches!(
                                        active_v.view_mode,
                                        crate::config::config::ViewMode::Details
                                    ) {
                                        let max_chars = fast_items
                                            .iter()
                                            .take(500)
                                            .map(|it| it.name.chars().count())
                                            .max()
                                            .unwrap_or(24);
                                        active_v.column_widths.name =
                                            ((max_chars as f32) * 7.5 + 56.0).clamp(180.0, 520.0);
                                    }
                                }
                            if is_secondary {
                                    if matches!(this.state.secondary_view.view_mode, crate::config::config::ViewMode::Tree) {
                                        this.state.secondary_view.tree_top_items = fast_items.clone();
                                        this.state.secondary_view.items = fast_items;
                                        this.state.secondary_view.rebuild_tree_items();
                                    } else {
                                        this.state.secondary_view.tree_top_items.clear();
                                        this.state.secondary_view.tree_depths.clear();
                                        this.state.secondary_view.items = fast_items;
                                        this.state.secondary_view.bump_items_revision();
                                    }
                                    this.state.secondary_file_items.update(cx, |m, _| {
                                        m.items = this.state.secondary_view.items.clone();
                                        m.selected_indices =
                                            this.state.secondary_view.selected_indices.clone();
                                    });
                                    this.state.secondary_view.primary_path = p1.clone();
                                    this.state.main_view.secondary_path = Some(p1.clone());
                                    this.state.secondary_view.folder_background = new_bg;
                                    this.state.secondary_view.access_denied = is_access_denied;
                                    this.state.secondary_view.load_error = load_error_for_view.clone();
                                } else {
                                    if matches!(this.state.main_view.view_mode, crate::config::config::ViewMode::Tree) {
                                        this.state.main_view.tree_top_items = fast_items.clone();
                                        this.state.main_view.items = fast_items;
                                        this.state.main_view.rebuild_tree_items();
                                    } else {
                                        this.state.main_view.tree_top_items.clear();
                                        this.state.main_view.tree_depths.clear();
                                        this.state.main_view.items = fast_items;
                                        this.state.main_view.bump_items_revision();
                                    }
                                    this.state.file_items.update(cx, |m, _| {
                                        m.items = this.state.main_view.items.clone();
                                        m.selected_indices =
                                            this.state.main_view.selected_indices.clone();
                                    });
                                    if let Some(child_name) =
                                        this.state.pending_select_child_name.take()
                                        && let Some(found_idx) = this
                                            .state
                                            .main_view
                                            .items
                                            .iter()
                                            .position(|it| it.name == child_name)
                                    {
                                        let pf = crate::core::navigation_manager::PaneFocus::Primary;
                                        this.select_item_in_pane(pf, found_idx, false, false, cx);
                                        this.scroll_item_into_view(pf, found_idx);
                                    }
                                    this.state.main_view.primary_path = p1.clone();
                                    this.state.main_view.folder_background = new_bg;
                                    this.state.main_view.access_denied = is_access_denied;
                                    this.state.main_view.load_error = load_error_for_view.clone();
                                }

                                if this.state.active_pane_focus() == pane_focus {
                                    this.state.nav_bar.update_path(p1.clone());
                                    this.state.sidebar.set_active(&p1);
                                    #[cfg(windows)]
                                    if !is_virtual_archive && p1.as_path().is_dir() {
                                        let jl_path = p1.clone();
                                        cx.background_executor()
                                            .spawn(async move {
                                                let jl = crate::platform::windows::jump_list_service::JumpListService::new();
                                                let _ = crate::core::transfer::io_handle()
                                                    .block_on(jl.add_recent_folder(jl_path));
                                            })
                                            .detach();
                                    }
                                    let items_ref = &this.state.pane_view(pane_focus).items;
                                    let folder_count = items_ref
                                        .iter()
                                        .filter(|i| matches!(i.file_type, FileType::Directory))
                                        .count();
                                    let file_count = items_ref.len() - folder_count;
                                    this.state
                                        .status_bar
                                        .sync(items_ref.len(), folder_count, file_count);
                                }

                                this.apply_directory_tags_map(all_tags_map, cx);
                                this.sync_pane_icon_paths();
                                cx.notify();
                            }
                        })
                        .ok();
                }

                // =================================================================
                // PHASE 2: Enrich items with full metadata in O(1)-indexed batches
                // =================================================================
                if !is_virtual_archive && !indexed_paths.is_empty() {
                    let batch_size = 2048;
                    for chunk in indexed_paths.chunks(batch_size) {
                        if cancel_token.is_cancelled() {
                            return;
                        }
                        let chunk = chunk.to_vec();
                        let token_p2 = cancel_token.clone();
                        #[cfg_attr(not(windows), allow(unused_variables))]
                        let is_cloud_root = crate::platform::cloud_filter_service::CloudFilterService::is_cloud_provider_path(&path_clone);
                        let enriched = async_cx
                            .background_executor()
                            .spawn(async move {
                                let mut results: Vec<EnrichedMetadataRow> =
                                    Vec::with_capacity(chunk.len());
                                for (idx, path) in &chunk {
                                    if token_p2.is_cancelled() {
                                        break;
                                    }
                                    if let Ok(meta) = std::fs::metadata(path.as_path()) {
                                        let size = if meta.is_dir() {
                                            crate::storage::folder_size::cached_size(path.as_path())
                                                .unwrap_or(0)
                                        } else {
                                            meta.len()
                                        };
                                        let modified = meta.modified().ok();
                                        let created = meta.created().ok();
                                        #[cfg_attr(not(windows), allow(unused_mut))]
                                        let mut is_hidden = path
                                            .file_name()
                                            .map(|n| n.to_string_lossy().starts_with('.'))
                                            .unwrap_or(false);
                                        #[cfg(windows)]
                                        let (is_system, cloud_status) = {
                                            use std::os::windows::fs::MetadataExt;
                                            let attrs = meta.file_attributes();
                                            is_hidden = is_hidden
                                                || (attrs
                                                    & windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_HIDDEN.0)
                                                    != 0;
                                            let is_sys = (attrs
                                                & windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_SYSTEM.0)
                                                != 0;
                                            let cs = crate::platform::cloud_filter_service::CloudFilterService::status_from_win32_attrs(
                                                attrs,
                                                path.as_path(),
                                                is_cloud_root,
                                            );
                                            (is_sys, cs)
                                        };
                                        #[cfg(not(windows))]
                                        let (is_system, cloud_status) = (
                                            false,
                                            crate::platform::cloud_filter_service::CloudSyncStatus::NotTracked,
                                        );
                                        results.push((
                                            *idx,
                                            path.clone(),
                                            size,
                                            modified,
                                            created,
                                            is_hidden,
                                            is_system,
                                            cloud_status,
                                        ));
                                    }
                                }
                                results
                            })
                            .await;

                        if cancel_token.is_cancelled() {
                            return;
                        }

                        if !enriched.is_empty() {
                            let target_dir = path_clone.clone();
                            this_weak
                                .update(&mut async_cx, |this, cx| {
                                if is_secondary {
                                        let fi = this.state.secondary_file_items.clone();
                                        apply_enriched_batch_to_view(
                                            &mut this.state.secondary_view,
                                            &fi,
                                            &target_dir,
                                            enriched,
                                            cx,
                                        );
                                    } else {
                                        let fi = this.state.file_items.clone();
                                        apply_enriched_batch_to_view(
                                            &mut this.state.main_view,
                                            &fi,
                                            &target_dir,
                                            enriched,
                                            cx,
                                        );
                                    }
                                    cx.notify();
                                })
                                .ok();
                        }
                    }
                }

                // =================================================================
                // PHASE 2.5: Background Git branch + single-pass status scan
                // =================================================================
                if !is_virtual_archive && !cancel_token.is_cancelled() {
                    let git_path = path_clone.clone();
                    let git_weak = this_weak.clone();
                    let mut git_cx = async_cx.clone();
                    let token_git = cancel_token.clone();
                    let token_outer = cancel_token.clone();
                    let fg = git_cx.foreground_executor().clone();
                    let bg = git_cx.background_executor().clone();
                    let git_path_apply = path_clone.clone();
                    fg.spawn(async move {
                        let (branch, ahead_behind, git_statuses) = bg
                            .spawn(async move {
                                if token_git.is_cancelled() {
                                    return (None, (0, 0), std::collections::HashMap::new());
                                }
                                let b = GitService::get_branch(&git_path);
                                let ab = if b.is_some() {
                                    GitService::get_ahead_behind(&git_path).unwrap_or((0, 0))
                                } else {
                                    (0, 0)
                                };
                                let statuses = if b.is_some() {
                                    GitService::get_directory_statuses(&git_path)
                                } else {
                                    std::collections::HashMap::new()
                                };
                                (b, ab, statuses)
                            })
                            .await;
                        if token_outer.is_cancelled() {
                            return;
                        }
                        git_weak
                            .update(&mut git_cx, |this, cx| {
                                this.state.update_dir_snapshot_git_branch(
                                    &git_path_apply,
                                    branch.clone(),
                                );
                                if this.state.active_pane_focus() == pane_focus {
                                    this.state.status_bar.show_git_actions = branch.is_some();
                                    if branch.is_none() {
                                        this.state.status_bar.git_popover_open = false;
                                    }
                                    this.state.status_bar.git_ahead = ahead_behind.0;
                                    this.state.status_bar.git_behind = ahead_behind.1;
                                    this.state.status_bar.git_branch = branch;
                                }
                                let dir_prefix = git_path_apply.as_path();
                                for cache in [
                                    &mut this.state.main_view.git_status_cache,
                                    &mut this.state.secondary_view.git_status_cache,
                                ] {
                                    cache.retain(|k, _| !k.as_path().starts_with(dir_prefix));
                                    if cache.len() > 8192 {
                                        cache.clear();
                                    }
                                    if !git_statuses.is_empty() {
                                        cache.extend(
                                            git_statuses.iter().map(|(k, v)| (k.clone(), *v)),
                                        );
                                    }
                                }
                                cx.notify();
                            })
                            .ok();
                    })
                    .detach();
                }

                // =================================================================
                // PHASE 2.6: Background subfolder size pre-index for current directory
                // =================================================================
                if !is_virtual_archive && calc_folder_sizes && !cancel_token.is_cancelled() {
                    let dir_target = path_clone.clone();
                    let sz_weak = this_weak.clone();
                    let mut sz_cx = async_cx.clone();
                    let token_sz = cancel_token.clone();
                    let token_sz_outer = cancel_token.clone();
                    let fg = sz_cx.foreground_executor().clone();
                    let uncached_dirs: Vec<(usize, FilesPath)> = sz_weak
                        .update(&mut sz_cx, |this, _| {
                            let items_ref = if is_secondary {
                                &this.state.secondary_view.items
                            } else {
                                &this.state.main_view.items
                            };
                            items_ref
                                .iter()
                                .enumerate()
                                .filter(|(_, it)| {
                                    matches!(it.file_type, FileType::Directory)
                                        && crate::storage::folder_size::peek_cached_size(
                                            it.path.as_path(),
                                        )
                                        .is_none()
                                })
                                .take(64)
                                .map(|(idx, it)| (idx, it.path.clone()))
                                .collect()
                        })
                        .unwrap_or_default();

                    if !uncached_dirs.is_empty() {
                        let (tx, rx) = tokio::sync::oneshot::channel();
                        std::thread::spawn(move || {
                            let mut out = Vec::with_capacity(uncached_dirs.len());
                            for (idx, fp) in uncached_dirs {
                                if token_sz.is_cancelled() {
                                    break;
                                }
                                let is_cancelled = || token_sz.is_cancelled();
                                let Some(sz) =
                                    crate::storage::folder_size::compute_and_store_cancellable(
                                        fp.as_path(),
                                        Some(&is_cancelled),
                                    )
                                else {
                                    break;
                                };
                                out.push((idx, fp, sz));
                            }
                            let _ = tx.send(out);
                        });
                        fg.spawn(async move {
                            let Ok(computed) = rx.await else {
                                return;
                            };
                            if token_sz_outer.is_cancelled() || computed.is_empty() {
                                return;
                            }
                            sz_weak
                                .update(&mut sz_cx, |this, cx| {
                                    let view = if is_secondary {
                                        &mut this.state.secondary_view
                                    } else {
                                        &mut this.state.main_view
                                    };
                                    if view.primary_path != dir_target {
                                        return;
                                    }
                                    for (idx, fp, sz) in computed {
                                        if let Some(it) = view.items.get_mut(idx)
                                            && it.path == fp {
                                                it.size = sz;
                                            }
                                    }
                                    view.bump_items_revision();
                                    cx.notify();
                                })
                                .ok();
                        })
                        .detach();
                    }
                }

                // =================================================================
                // PHASE 3: Start icon extraction for visible viewport items
                // =================================================================
                if !cancel_token.is_cancelled() {
                    this_weak
                        .update(&mut async_cx, |this, cx| {
                            this.load_icons(cx);
                            this.sync_pane_icon_paths();
                            cx.notify();
                        })
                        .ok();
                }
            })
            .detach();
    }

    /// Synchronize `icon_paths` and `icon_render_images` for both Primary and Secondary panes
    /// from the shared LRU caches in O(dir items).
    pub fn sync_pane_icon_paths(&mut self) {
        let main_dir = self.state.main_view.primary_path.as_path();
        let is_dual = self.state.main_view.pane_type == crate::ui::views::main_view::PaneType::Dual;
        let sec_dir = self.state.secondary_view.primary_path.as_path();
        if let Ok(cache) = self.state.icon_cache.lock() {
            let dir_index = self.state.icon_dir_index.lock();
            let mut map = crate::app_state::icon_paths_for_dir_indexed(
                &cache,
                &dir_index,
                main_dir,
            );
            if is_dual {
                let sec_map = crate::app_state::icon_paths_for_dir_indexed(
                    &cache,
                    &dir_index,
                    sec_dir,
                );
                self.state.secondary_view.icon_paths = sec_map.clone();
                map.extend(sec_map);
            }
            self.state.main_view.icon_paths = map;
        }
        if let Ok(rc) = self.state.render_icon_cache.lock() {
            let mut main_ri = std::collections::HashMap::new();
            let mut sec_ri = std::collections::HashMap::new();
            for (path, ri) in rc.iter() {
                let parent = path.as_path().parent();
                if parent == Some(main_dir) {
                    main_ri.insert(path.clone(), ri.clone());
                } else if is_dual && parent == Some(sec_dir) {
                    sec_ri.insert(path.clone(), ri.clone());
                    main_ri.insert(path.clone(), ri.clone());
                }
            }
            self.state.main_view.icon_render_images = main_ri;
            if is_dual {
                self.state.secondary_view.icon_render_images = sec_ri;
            }
        }
    }

    pub fn navigate_back(&mut self, cx: &mut Context<Self>) {
        let pane_focus = self.state.active_pane_focus();
        let is_dual = self.state.main_view.pane_type == crate::ui::views::main_view::PaneType::Dual;
        let maybe_path = self.state.navigation.update(cx, |nav, _cx| {
            if is_dual && pane_focus == PaneFocus::Secondary {
                nav.tabs.active_tab_mut().navigate_back_secondary()
            } else {
                nav.tabs.active_tab_mut().navigate_back()
            }
        });
        if let Some(path) = maybe_path {
            self.navigate_pane(path, pane_focus, cx);
        }
    }

    pub fn navigate_forward(&mut self, cx: &mut Context<Self>) {
        let pane_focus = self.state.active_pane_focus();
        let is_dual = self.state.main_view.pane_type == crate::ui::views::main_view::PaneType::Dual;
        let maybe_path = self.state.navigation.update(cx, |nav, _cx| {
            if is_dual && pane_focus == PaneFocus::Secondary {
                nav.tabs.active_tab_mut().navigate_forward_secondary()
            } else {
                nav.tabs.active_tab_mut().navigate_forward()
            }
        });
        if let Some(path) = maybe_path {
            self.navigate_pane(path, pane_focus, cx);
        }
    }

    pub fn navigate_up(&mut self, cx: &mut Context<Self>) {
        let pane_focus = self.state.active_pane_focus();
        let current = self.state.pane_view(pane_focus).primary_path.clone();
        let remember = self
            .state
            .settings
            .read(cx)
            .config()
            .actions
            .scroll_to_previous_folder_when_navigating_up;
        if remember {
            self.state.pending_select_child_name = current
                .as_path()
                .file_name()
                .map(|n| n.to_string_lossy().into_owned());
        } else {
            self.state.pending_select_child_name = None;
        }
        if let Ok(parent) = NavigationService::get_parent_path(&current) {
            self.navigate_pane(parent, pane_focus, cx);
        }
    }

    /// Navigate to the Home view (quick access dashboard)
    pub fn navigate_home(&mut self, cx: &mut Context<Self>) {
        self.navigate(FilesPath::new("Home"), cx);
    }

    /// Navigate to the root of the current drive/path in the active pane
    pub fn navigate_to_root(&mut self, cx: &mut Context<Self>) {
        let pane_focus = self.state.active_pane_focus();
        let path = self.state.pane_view(pane_focus).primary_path.clone();
        let mut current = path.clone();
        while let Ok(parent) = NavigationService::get_parent_path(&current) {
            if parent.as_path().to_string_lossy() == current.as_path().to_string_lossy() {
                break;
            }
            current = parent;
        }
        if current != path {
            self.navigate_pane(current, pane_focus, cx);
        }
    }

    /// Open the selected item (file or folder) in the currently active pane.
    pub fn open_item(&mut self, index: usize, cx: &mut Context<Self>) {
        let pane_focus = self.state.active_pane_focus();
        self.open_item_in_pane(pane_focus, index, cx);
    }

    /// Open the item at `index` in `pane_focus` (navigating into directories in that pane).
    pub fn open_item_in_pane(
        &mut self,
        pane_focus: PaneFocus,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        self.focus_pane(pane_focus, cx);
        let item_opt = self.state.pane_view(pane_focus).items.get(index).cloned();
        if let Some(item) = item_opt {
            if let Some(ref mut picker) = self.state.picker {
                match item.file_type {
                    FileType::Directory => {
                        if picker.config.mode.is_folder_only() {
                            picker.name_input.set_text(String::new());
                        }
                        picker.validation_error = None;
                        self.navigate_pane(item.path.clone(), pane_focus, cx);
                    }
                    FileType::File => {
                        if !picker.config.mode.is_folder_only() {
                            {
                                let view = self.state.pane_view_mut(pane_focus);
                                view.selected_indices.clear();
                                view.selected_indices.insert(index);
                                view.selection_anchor_index = Some(index);
                                view.last_clicked_index = Some(index);
                            }
                            self.sync_picker_name_from_selection();
                            self.confirm_picker(cx);
                        }
                    }
                    FileType::Symlink => {
                        if item.path.as_path().is_dir() {
                            if picker.config.mode.is_folder_only() {
                                picker.name_input.set_text(String::new());
                            }
                            picker.validation_error = None;
                            self.navigate_pane(item.path.clone(), pane_focus, cx);
                        } else if !picker.config.mode.is_folder_only() {
                            {
                                let view = self.state.pane_view_mut(pane_focus);
                                view.selected_indices.clear();
                                view.selected_indices.insert(index);
                                view.selection_anchor_index = Some(index);
                                view.last_clicked_index = Some(index);
                            }
                            self.sync_picker_name_from_selection();
                            self.confirm_picker(cx);
                        }
                    }
                }
                return;
            }

            match item.file_type {
                FileType::Directory => {
                    self.navigate_pane(item.path.clone(), pane_focus, cx);
                }
                FileType::File => {
                    // Windows Explorer-style: double-clicking a pure archive opens it as a browsable virtual folder.
                    // Installer/app packages (.msix, .appx, .jar, .vsix, .epub, etc.) launch with their OS handler.
                    if crate::storage::archive_service::ArchiveService::should_open_as_archive_on_activate(
                        item.path.as_path(),
                    ) {
                        self.navigate_pane(item.path.clone(), pane_focus, cx);
                        return;
                    }

                    // If opening a file from a Remote VFS URI (s3://, sftp://, ftp://, webdav://), download to temp first
                    let raw_item_path = item.path.as_path().to_string_lossy().into_owned();
                    if crate::storage::remote_vfs::is_remote_uri(&raw_item_path) {
                        let weak = cx.weak_entity();
                        let mut async_cx = cx.to_async();
                        let file_name = item.name.clone();
                        let bg = cx.background_executor().spawn(async move {
                            let parsed = crate::storage::remote_vfs::parse_remote_uri(&raw_item_path)?;
                            let dest = std::env::temp_dir()
                                .join("files-rs-remote")
                                .join(&file_name);
                            if let Some(parent) = dest.parent() {
                                let _ = std::fs::create_dir_all(parent);
                            }
                            crate::storage::remote_vfs::download_remote_file(&parsed, &dest)?;
                            Ok::<_, anyhow::Error>(dest)
                        });
                        cx.foreground_executor()
                            .spawn(async move {
                                match bg.await {
                                    Ok(temp_path) => {
                                        let _ = weak.update(&mut async_cx, |this, cx| {
                                            this.open_os_path_with_feedback(&temp_path, cx);
                                        });
                                    }
                                    Err(err) => {
                                        let _ = weak.update(&mut async_cx, |this, cx| {
                                            this.push_toast(
                                                format!("Remote download failed: {err}"),
                                                crate::ui::components::status_center::ToastSeverity::Warning,
                                                cx,
                                            );
                                        });
                                    }
                                }
                            })
                            .detach();
                        return;
                    }

                    // If opening a file from inside a virtual archive folder, safely extract it to temp first
                    if let Some((arch_path, inner_rel)) =
                        crate::storage::archive_service::ArchiveService::split_archive_path(
                            item.path.as_path(),
                        )
                        && !inner_rel.is_empty() {
                            let weak = cx.weak_entity();
                            let mut async_cx = cx.to_async();
                            let name = item.name.clone();
                            let bg = cx.background_executor().spawn(async move {
                                crate::storage::archive_service::ArchiveService::extract_single_entry_to_temp(
                                    &arch_path,
                                    &inner_rel,
                                    256 * 1024 * 1024,
                                    None,
                                )
                            });
                            cx.foreground_executor()
                                .spawn(async move {
                                    match bg.await {
                                        Ok(temp_path) => {
                                            let _ = weak.update(&mut async_cx, |this, cx| {
                                                this.open_os_path_with_feedback(&temp_path, cx);
                                            });
                                        }
                                        Err(e) => {
                                            let _ = weak.update(&mut async_cx, |this, cx| {
                                                this.state.status_center.push_notification(
                                                    format!("Cannot open {}", name),
                                                    e.to_string(),
                                                    crate::ui::components::status_center::ToastSeverity::Error,
                                                    None,
                                                );
                                                cx.notify();
                                            });
                                        }
                                    }
                                })
                                .detach();
                            return;
                        }

                    self.open_os_path_with_feedback(item.path.as_path(), cx);
                }
                FileType::Symlink => {
                    if item.path.as_path().is_dir() {
                        self.navigate_pane(item.path.clone(), pane_focus, cx);
                    } else {
                        self.open_os_path_with_feedback(item.path.as_path(), cx);
                    }
                }
            }
        }
    }

    /// Open a Home Recent entry: navigate if it's a directory or pure archive, otherwise launch via the OS.
    pub fn open_home_recent_entry(&mut self, path: FilesPath, cx: &mut Context<Self>) {
        let p = path.as_path().to_path_buf();
        if p.is_dir()
            || crate::storage::archive_service::ArchiveService::should_open_as_archive_on_activate(
                &p,
            )
        {
            self.navigate(path, cx);
        } else {
            self.open_os_path_with_feedback(&p, cx);
        }
    }

    fn open_os_path_with_feedback(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        #[cfg(windows)]
        {
            let path_buf = dunce::simplified(path).to_path_buf();
            let display_name = path_buf
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path_buf.display().to_string());
            let weak = cx.weak_entity();
            let mut async_cx = cx.to_async();

            let bg = cx.background_executor().spawn(async move {
                use std::ffi::OsStr;
                use std::os::windows::ffi::OsStrExt;
                use windows::Win32::Foundation::GetLastError;
                use windows::Win32::UI::Shell::{
                    ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_UNICODE, SHELLEXECUTEINFOW,
                };
                use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

                let _com = crate::platform::windows_interop::ComGuard::sta();

                let path_wide: Vec<u16> = OsStr::new(&path_buf)
                    .encode_wide()
                    .chain(std::iter::once(0))
                    .collect();
                let dir_wide: Option<Vec<u16>> =
                    crate::platform::shell::resolve_launch_working_dir(&path_buf).map(|p| {
                        p.as_os_str()
                            .encode_wide()
                            .chain(std::iter::once(0))
                            .collect()
                    });
                let open_verb: Vec<u16> = "open".encode_utf16().chain(std::iter::once(0)).collect();

                let run_shell_exec = |verb: windows::core::PCWSTR| -> Result<(), u32> {
                    let mut sei = SHELLEXECUTEINFOW {
                        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
                        // SEE_MASK_NOASYNC ensures the worker thread waits for COM/DDE/UAC launch
                        // completion before dropping ComGuard and returning.
                        fMask: SEE_MASK_NOASYNC | SEE_MASK_UNICODE,
                        lpVerb: verb,
                        lpFile: windows::core::PCWSTR(path_wide.as_ptr()),
                        lpDirectory: dir_wide
                            .as_ref()
                            .map(|d| windows::core::PCWSTR(d.as_ptr()))
                            .unwrap_or(windows::core::PCWSTR::null()),
                        nShow: SW_SHOWNORMAL.0,
                        ..Default::default()
                    };
                    match unsafe { ShellExecuteExW(&mut sei) } {
                        Ok(()) => Ok(()),
                        Err(_) => {
                            let code = unsafe { GetLastError().0 };
                            Err(code)
                        }
                    }
                };

                let first_res = run_shell_exec(windows::core::PCWSTR::null());
                let final_res = match first_res {
                    Ok(()) => Ok(()),
                    // Retry explicitly with "open" if the default verb is missing/unassociated.
                    Err(code @ (1155 | 31 | 2)) => {
                        let is_exec = path_buf
                            .extension()
                            .and_then(|e| e.to_str())
                            .map(|e| {
                                matches!(
                                    e.to_ascii_lowercase().as_str(),
                                    "exe" | "bat" | "cmd" | "com" | "msi" | "scr"
                                )
                            })
                            .unwrap_or(false);
                        if is_exec {
                            run_shell_exec(windows::core::PCWSTR(open_verb.as_ptr()))
                        } else {
                            Err(code)
                        }
                    }
                    Err(code) => Err(code),
                };

                if let Err(code) = final_res {
                    let detail = match code {
                        // ERROR_CANCELLED: user dismissed UAC prompt
                        1223 => return (path_buf, display_name, Some((code, String::new()))),
                        2 | 3 => "The file or path could not be found.".to_string(),
                        5 => "Access was denied by Windows or another policy.".to_string(),
                        26 | 32 => {
                            "The file is currently in use or locked by another program (sharing violation)."
                                .to_string()
                        }
                        126 => "A required DLL or module could not be found (error 126).".to_string(),
                        740 => "Administrator privileges are required to run this file.".to_string(),
                        1155 | 31 => "No app is associated with this file type.".to_string(),
                        1260 => "Blocked by Windows Group Policy or SmartScreen.".to_string(),
                        _ => format!("Windows shell launch failed (error {}).", code),
                    };
                    return (path_buf, display_name, Some((code, detail)));
                }
                (path_buf, display_name, None)
            });

            cx.foreground_executor()
                .spawn(async move {
                    let (path_buf, display_name, err_opt) = bg.await;
                    if let Some((code, detail)) = err_opt {
                        if code == 1223 {
                            tracing::info!(
                                "ShellExecuteExW cancelled by user for {:?}",
                                path_buf
                            );
                            return;
                        }
                        tracing::warn!(
                            "ShellExecuteExW failed for {:?} (error {}): {}",
                            path_buf,
                            code,
                            detail
                        );
                        let _ = weak.update(&mut async_cx, |this, cx| {
                            this.state.status_center.push_notification(
                                format!("Could not open {}", display_name),
                                detail,
                                crate::ui::components::status_center::ToastSeverity::Error,
                                None,
                            );
                            cx.notify();
                        });
                    }
                })
                .detach();
        }
        #[cfg(target_os = "macos")]
        {
            let _ = cx;
            let _ = std::process::Command::new("open")
                .arg(path)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let _ = cx;
            let _ = std::process::Command::new("xdg-open")
                .arg(path)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();
        }
    }

    pub fn navigate_from_edit(&mut self, path: FilesPath, cx: &mut Context<Self>) {
        self.state.nav_bar.edit_mode = false;
        self.navigate(path, cx);
    }

    /// Open the sibling folders dropdown for a given parent path.
    pub fn open_sibling_dropdown(&mut self, parent_path: FilesPath, cx: &mut Context<Self>) {
        self.state.nav_bar.load_siblings(&parent_path);
        let siblings = self.state.nav_bar.siblings.clone();
        self.state.nav_bar.open_dropdown_parent = Some(parent_path.clone());
        self.state.active_dialog = Some(DialogType::SiblingDropdown {
            parent_path,
            siblings,
        });
        cx.notify();
    }

    /// Navigate to a sibling folder from the dropdown.
    pub fn navigate_to_sibling(&mut self, sibling_path: FilesPath, cx: &mut Context<Self>) {
        self.state.active_dialog = None;
        self.navigate(sibling_path, cx);
    }

    pub fn open_in_new_tab(&mut self, path: FilesPath, cx: &mut Context<Self>) {
        let mode = self.state.active_view().view_mode;
        let zoom = self.state.active_view().zoom_level;
        let switch = self
            .state
            .settings
            .read(cx)
            .config()
            .session
            .always_switch_to_new_tab;
        let new_idx = self.state.navigation.update(cx, |nav, _cx| {
            let prev = nav.tabs.active_tab_index;
            nav.tabs.add_tab_with_zoom(path, mode, zoom);
            let created = nav.tabs.active_tab_index;
            if !switch {
                nav.tabs.active_tab_index = prev;
            }
            created
        });
        self.state.tab_drag.new_tab_anim = Some((new_idx, 0.0));
        if switch {
            self.ensure_active_tab_visible(cx);
            self.sync_active_tab_to_views(cx);
        }
        self.load_tab_thumbnails(cx);
        cx.notify();
    }

    pub fn open_in_new_window(&mut self, path: FilesPath, cx: &mut Context<Self>) {
        let mode = self.state.active_view().view_mode;
        let zoom = self.state.active_view().zoom_level;
        let tab = crate::core::navigation_manager::TabState::new_with_zoom(path, mode, zoom);
        self.open_tab_state_in_new_window(tab, None, cx);
    }

    /// Open a new independent `AppWindow` initialized with `tab` (preserving its full history,
    /// dual-pane secondary path, view mode, zoom level, and pin state) at optional screen coordinates.
    pub fn open_tab_state_in_new_window(
        &mut self,
        tab: crate::core::navigation_manager::TabState,
        screen_origin: Option<(f32, f32)>,
        cx: &mut Context<Self>,
    ) {
        let progress_engine = self.state.progress_engine.clone();
        let db = self.state.db.clone();
        let fi_res = cx.reserve_entity();
        let file_items = cx.insert_entity(fi_res, |_| {
            crate::ui::views::main_view::FileItems::default()
        });
        let primary_path = tab.path.clone();
        let view_mode = tab.view_mode;
        let has_secondary = tab.secondary_pane_path.is_some();
        let primary_path_for_nav = primary_path.clone();

        let new_nav = cx.new(move |_cx| {
            let mut nav =
                crate::core::navigation_manager::NavigationState::new(primary_path_for_nav.clone(), view_mode);
            nav.tabs.tabs = vec![tab];
            nav.tabs.active_tab_index = 0;
            if has_secondary {
                nav.pane_layout = crate::core::navigation_manager::PaneLayout::Vertical;
            }
            nav
        });

        let (mica_enabled, mica_alt, transparent_window, backdrop_material) = {
            let s = self.state.settings.read(cx);
            let app = &s.config().appearance;
            (app.mica_enabled, app.mica_alt, app.transparent_window, app.backdrop_material.clone())
        };

        let app_state = AppState::new(
            primary_path,
            file_items,
            self.state.settings.clone(),
            self.state.localization.clone(),
            new_nav,
            progress_engine.clone(),
            db,
            cx,
        );

        let origin = if let Some((sx, sy)) = screen_origin {
            gpui::point(gpui::px((sx - 100.0).max(0.0)), gpui::px((sy - 16.0).max(0.0)))
        } else {
            let cur = self.state.last_window_origin;
            gpui::point(cur.x + gpui::px(36.0), cur.y + gpui::px(36.0))
        };

        let window_background = if transparent_window {
            gpui::WindowBackgroundAppearance::Transparent
        } else if mica_enabled && mica_alt {
            gpui::WindowBackgroundAppearance::MicaAltBackdrop
        } else if mica_enabled {
            gpui::WindowBackgroundAppearance::MicaBackdrop
        } else if backdrop_material.eq_ignore_ascii_case("acrylic") {
            gpui::WindowBackgroundAppearance::Blurred
        } else {
            gpui::WindowBackgroundAppearance::Opaque
        };

        let options = gpui::WindowOptions {
            window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds {
                origin,
                size: gpui::size(gpui::Pixels::from(1200.0), gpui::Pixels::from(760.0)),
            })),
            window_min_size: Some(gpui::size(gpui::Pixels::from(500.0), gpui::Pixels::from(340.0))),
            titlebar: None,
            window_background,
            ..gpui::WindowOptions::default()
        };

        let open_task = cx.open_window(options, move |window, cx| {
            let rx = progress_engine.subscribe();
            cx.new(|cx| AppWindow::new(app_state, rx, window, cx))
        });
        cx.spawn(async move |_, _| {
            if let Err(e) = open_task.await {
                tracing::error!("Failed to open new window: {:?}", e);
            }
        })
        .detach();
    }
}
