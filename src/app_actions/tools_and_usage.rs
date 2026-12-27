//! `AppWindow` actions for Disk Usage Analyzer (WizTree treemap) and Filee-style local file tools.

use crate::app_state::AppWindow;
use crate::core::file_tools::FileToolAction;
use crate::ui::components::dialogs::disk_usage_dialog::DiskUsageDialogState;
use crate::ui::components::dialogs::file_tools_dialog::FileToolsDialogState;
use crate::ui::components::dialogs::DialogType;
use crate::ui::components::radial_dial::RadialDialState;
use crate::ui::components::status_center::ToastSeverity;
use gpui::*;
use std::path::PathBuf;

impl AppWindow {
    /// Add the active pane's directory to the Spec 05 semantic indexing allowlist.
    pub fn add_semantic_index_current_folder(&mut self, cx: &mut Context<Self>) {
        let dir_str = self
            .state
            .active_view()
            .primary_path
            .as_path()
            .to_string_lossy()
            .into_owned();
        if dir_str.is_empty() || dir_str == "home" {
            return;
        }
        self.state.settings.update(cx, |s, _| {
            if !s
                .config
                .search_indexing
                .allowlist_folders
                .iter()
                .any(|f| f.eq_ignore_ascii_case(&dir_str))
            {
                s.config.search_indexing.allowlist_folders.push(dir_str.clone());
                let _ = s.config.save();
            }
        });
        cx.notify();
    }

    /// Remove a folder from the Spec 05 semantic indexing allowlist.
    pub fn remove_semantic_index_folder(&mut self, folder: String, cx: &mut Context<Self>) {
        self.state.settings.update(cx, |s, _| {
            s.config
                .search_indexing
                .allowlist_folders
                .retain(|f| f != &folder);
            let _ = s.config.save();
        });
        cx.notify();
    }

    /// Run Tier 1 FTS5 metadata + sidecar subtitle indexing into `semantic.db` off-thread.
    pub fn run_semantic_tier1_index_now(&mut self, cx: &mut Context<Self>) {
        let folders = self
            .state
            .settings
            .read(cx)
            .config()
            .search_indexing
            .allowlist_folders
            .clone();
        if folders.is_empty() {
            self.state.status_center.push_notification(
                "Semantic Indexing",
                "Add at least one folder to the allowlist before indexing.".to_string(),
                crate::ui::components::status_center::NotificationSeverity::Warning,
                None,
            );
            cx.notify();
            return;
        }
        self.state.status_center.push_notification(
            "Semantic Indexing",
            format!("Indexing {} allowlisted folder(s) (Tier 1 FTS5)...", folders.len()),
            crate::ui::components::status_center::NotificationSeverity::Info,
            None,
        );
        cx.notify();

        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            use crate::core::semantic_db::*;
            let db_dir = dirs::data_dir()
                .unwrap_or_else(|| std::path::PathBuf::from("."))
                .join("files-rs");
            std::fs::create_dir_all(&db_dir)?;
            let mut db = SemanticDb::open(&db_dir.join("semantic.db"))?;
            let mut files_indexed = 0usize;
            let mut chunks_indexed = 0usize;
            for root in folders {
                let root_path = std::path::Path::new(&root);
                if !root_path.exists() {
                    continue;
                }
                for entry in walkdir::WalkDir::new(root_path).into_iter().flatten() {
                    if !entry.file_type().is_file() {
                        continue;
                    }
                    let path = entry.path();
                    let kind = classify_media_kind(path);
                    let ext = path
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    let is_sub = matches!(ext.as_str(), "srt" | "vtt" | "ass" | "ssa");
                    if kind == "other" && !is_sub {
                        continue;
                    }
                    let Ok((file_size, mtime_ns)) = file_size_and_mtime_ns(path) else {
                        continue;
                    };
                    let fast_hash = fast_fingerprint_64(path).unwrap_or(0);
                    let fname = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let parsed = parse_media_title_year(&fname);
                    let path_str = path.to_string_lossy().into_owned();
                    let input = IndexedFileInput {
                        path: path_str.clone(),
                        file_size,
                        mtime_ns,
                        fast_hash,
                        title: parsed.title.clone(),
                        year: parsed.year,
                        codec: parsed.codec,
                        width: None,
                        height: None,
                        duration_ms: None,
                        media_kind: kind.to_string(),
                        has_subtitles: is_sub,
                        tier_mask: 1,
                    };
                    let Ok(file_id) = db.upsert_file(&input) else {
                        continue;
                    };
                    files_indexed += 1;
                    let chunks: Vec<(i64, i64, String)> = if is_sub {
                        if let Ok(text) = std::fs::read_to_string(path) {
                            let cues = if matches!(ext.as_str(), "ass" | "ssa") {
                                parse_ass_subtitles(&text)
                            } else {
                                parse_srt_or_vtt(&text)
                            };
                            chunk_subtitles(&cues, 400)
                        } else {
                            Vec::new()
                        }
                    } else {
                        vec![(0, 0, format!("{} {}", parsed.title, fname))]
                    };
                    if let Ok(ids) = db.replace_chunks(
                        file_id,
                        &parsed.title,
                        &path_str,
                        if is_sub { "subtitle" } else { "metadata" },
                        &chunks,
                    ) {
                        chunks_indexed += ids.len();
                    }
                }
            }
            anyhow::Ok((files_indexed, chunks_indexed))
        });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| match res {
                    Ok((files, chunks)) => {
                        this.state.status_center.push_notification(
                            "Semantic Indexing Complete",
                            format!("Indexed {files} file(s) and {chunks} FTS5 chunk(s)."),
                            crate::ui::components::status_center::NotificationSeverity::Success,
                            None,
                        );
                        cx.notify();
                    }
                    Err(err) => {
                        this.state.status_center.push_notification(
                            "Semantic Indexing Failed",
                            err.to_string(),
                            crate::ui::components::status_center::NotificationSeverity::Error,
                            None,
                        );
                        cx.notify();
                    }
                });
            })
            .detach();
    }

    /// Close the StatusBar Git branch & sync popover.
    pub fn close_git_branch_popover(&mut self, cx: &mut Context<Self>) {
        if self.state.status_bar.git_popover_open {
            self.state.status_bar.git_popover_open = false;
            cx.notify();
        }
    }

    /// Switch active tab in the StatusBar Git popover (`0` = Changes, `1` = Branches, `2` = History).
    pub fn set_git_popover_tab(&mut self, tab: u8, cx: &mut Context<Self>) {
        self.state.status_bar.git_popover_tab = tab.min(2);
        cx.notify();
    }

    /// Reload Git popover data (`branches`, `ahead_behind`, `changed_files`, `recent_commits`) off-thread.
    pub fn refresh_git_popover_data(&mut self, cx: &mut Context<Self>) {
        let dir = self.state.active_view().primary_path.clone();
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            let branches = files_core::git_service::GitService::list_local_branches(&dir);
            let ab = files_core::git_service::GitService::get_ahead_behind(&dir).unwrap_or((0, 0));
            let changes = files_core::git_service::GitService::get_changed_files(&dir);
            let commits = files_core::git_service::GitService::recent_commits(&dir, 15);
            (branches, ab, changes, commits)
        });
        cx.foreground_executor()
            .spawn(async move {
                let (branches, ab, changes, commits) = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    this.state.status_bar.git_branches = branches;
                    this.state.status_bar.git_ahead = ab.0;
                    this.state.status_bar.git_behind = ab.1;
                    this.state.status_bar.git_changed_files = changes;
                    this.state.status_bar.git_recent_commits = commits;
                    cx.notify();
                });
            })
            .detach();
    }

    /// Stage a single file inside the Git popover.
    pub fn git_stage_file(&mut self, rel_path: String, cx: &mut Context<Self>) {
        let dir = self.state.active_view().primary_path.clone();
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            files_core::git_service::GitService::stage_file(&dir, &rel_path)
        });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    if let Err(e) = res {
                        this.state.status_center.push_notification(
                            "Git Stage Failed",
                            e.to_string(),
                            crate::ui::components::status_center::NotificationSeverity::Error,
                            None,
                        );
                    }
                    this.refresh_git_popover_data(cx);
                    this.refresh(cx);
                });
            })
            .detach();
    }

    /// Unstage a single file inside the Git popover.
    pub fn git_unstage_file(&mut self, rel_path: String, cx: &mut Context<Self>) {
        let dir = self.state.active_view().primary_path.clone();
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            files_core::git_service::GitService::unstage_file(&dir, &rel_path)
        });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    if let Err(e) = res {
                        this.state.status_center.push_notification(
                            "Git Unstage Failed",
                            e.to_string(),
                            crate::ui::components::status_center::NotificationSeverity::Error,
                            None,
                        );
                    }
                    this.refresh_git_popover_data(cx);
                    this.refresh(cx);
                });
            })
            .detach();
    }

    /// Stage all changes inside the Git popover.
    pub fn git_stage_all(&mut self, cx: &mut Context<Self>) {
        let dir = self.state.active_view().primary_path.clone();
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx
            .background_executor()
            .spawn(async move { files_core::git_service::GitService::stage_all(&dir) });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    if let Err(e) = res {
                        this.state.status_center.push_notification(
                            "Git Stage All Failed",
                            e.to_string(),
                            crate::ui::components::status_center::NotificationSeverity::Error,
                            None,
                        );
                    }
                    this.refresh_git_popover_data(cx);
                    this.refresh(cx);
                });
            })
            .detach();
    }

    /// Commit staged changes using `status_bar.git_commit_input.text`.
    pub fn git_commit_staged(&mut self, cx: &mut Context<Self>) {
        let message = self.state.status_bar.git_commit_input.text.clone();
        if message.trim().is_empty() {
            return;
        }
        let dir = self.state.active_view().primary_path.clone();
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            files_core::git_service::GitService::commit_staged(&dir, &message)
        });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| match res {
                    Ok(short_oid) => {
                        this.state.status_bar.git_commit_input =
                            crate::ui::components::text_input::TextInputState::new("");
                        this.state.status_center.push_notification(
                            "Git Commit",
                            format!("Created commit {short_oid}"),
                            crate::ui::components::status_center::NotificationSeverity::Success,
                            None,
                        );
                        this.refresh_git_popover_data(cx);
                        this.refresh(cx);
                    }
                    Err(e) => {
                        this.state.status_center.push_notification(
                            "Git Commit Failed",
                            e.to_string(),
                            crate::ui::components::status_center::NotificationSeverity::Error,
                            None,
                        );
                        cx.notify();
                    }
                });
            })
            .detach();
    }

    /// Create and check out a new local branch using `status_bar.git_new_branch_input.text`.
    pub fn git_create_branch(&mut self, cx: &mut Context<Self>) {
        let name = self.state.status_bar.git_new_branch_input.text.trim().to_string();
        if name.is_empty() {
            return;
        }
        let dir = self.state.active_view().primary_path.clone();
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let name_bg = name.clone();
        let bg = cx.background_executor().spawn(async move {
            files_core::git_service::GitService::create_branch(&dir, &name_bg, true)
        });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| match res {
                    Ok(()) => {
                        this.state.status_bar.git_new_branch_input =
                            crate::ui::components::text_input::TextInputState::new("");
                        this.state.status_center.push_notification(
                            "Git Branch Created",
                            format!("Switched to new branch '{name}'"),
                            crate::ui::components::status_center::NotificationSeverity::Success,
                            None,
                        );
                        this.refresh_git_popover_data(cx);
                        this.refresh(cx);
                    }
                    Err(e) => {
                        this.state.status_center.push_notification(
                            "Git Branch Failed",
                            e.to_string(),
                            crate::ui::components::status_center::NotificationSeverity::Error,
                            None,
                        );
                        cx.notify();
                    }
                });
            })
            .detach();
    }

    /// Toggle the StatusBar Git branch & sync popover, loading local branches off-thread.
    pub fn toggle_git_branch_popover(&mut self, cx: &mut Context<Self>) {
        if self.state.status_bar.git_popover_open {
            self.state.status_bar.git_popover_open = false;
            cx.notify();
            return;
        }
        self.state.status_bar.git_popover_open = true;
        cx.notify();
        self.refresh_git_popover_data(cx);
    }

    /// Checkout a local Git branch off-thread and refresh the active pane.
    pub fn checkout_git_branch(&mut self, branch: String, cx: &mut Context<Self>) {
        let dir = self.state.active_view().primary_path.clone();
        self.state.status_bar.git_popover_open = false;
        cx.notify();

        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let branch_bg = branch.clone();
        let bg = cx.background_executor().spawn(async move {
            files_core::git_service::GitService::checkout_branch(&dir, &branch_bg)
        });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| match res {
                    Ok(()) => {
                        this.state.status_center.push_notification(
                            "Git Checkout",
                            format!("Switched to branch '{branch}'"),
                            crate::ui::components::status_center::NotificationSeverity::Success,
                            None,
                        );
                        this.refresh(cx);
                    }
                    Err(e) => {
                        this.state.status_center.push_notification(
                            "Git Checkout Failed",
                            e.to_string(),
                            crate::ui::components::status_center::NotificationSeverity::Error,
                            None,
                        );
                        cx.notify();
                    }
                });
            })
            .detach();
    }

    /// Run `git fetch` / `git pull` / `git push` off-thread without spawning a console window.
    pub fn run_git_sync_action(&mut self, op: &'static str, cx: &mut Context<Self>) {
        let dir = self.state.active_view().primary_path.as_path().to_path_buf();
        self.state.status_bar.git_popover_open = false;
        cx.notify();

        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            let mut cmd = std::process::Command::new("git");
            cmd.current_dir(&dir).arg(op);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
            }
            cmd.output()
        });
        cx.foreground_executor()
            .spawn(async move {
                let out = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| match out {
                    Ok(o) if o.status.success() => {
                        this.state.status_center.push_notification(
                            format!("Git {op}"),
                            format!("`git {op}` completed successfully."),
                            crate::ui::components::status_center::NotificationSeverity::Success,
                            None,
                        );
                        this.refresh(cx);
                    }
                    Ok(o) => {
                        let stderr = String::from_utf8_lossy(&o.stderr).trim().to_string();
                        this.state.status_center.push_notification(
                            format!("Git {op} Failed"),
                            if stderr.is_empty() {
                                format!("`git {op}` exited with {}", o.status)
                            } else {
                                stderr
                            },
                            crate::ui::components::status_center::NotificationSeverity::Error,
                            None,
                        );
                        cx.notify();
                    }
                    Err(e) => {
                        this.state.status_center.push_notification(
                            format!("Git {op} Failed"),
                            e.to_string(),
                            crate::ui::components::status_center::NotificationSeverity::Error,
                            None,
                        );
                        cx.notify();
                    }
                });
            })
            .detach();
    }

    /// Start a background parallel WizTree-style scan with live progress & ETA into `self.state.disk_usage`.
    pub(crate) fn start_disk_usage_scan(
        &mut self,
        path: PathBuf,
        history: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        self.start_disk_usage_scan_opts(path, history, false, cx);
    }

    pub(crate) fn start_disk_usage_scan_opts(
        &mut self,
        path: PathBuf,
        history: Vec<PathBuf>,
        force_rescan: bool,
        cx: &mut Context<Self>,
    ) {
        // Cancel any previous in-flight scan
        if let Some(ref prev) = self.state.disk_usage
            && let Some(ref p) = prev.progress
        {
            p.cancel();
        }

        let next_req_id = self
            .state
            .disk_usage
            .as_ref()
            .map(|d| d.request_id.wrapping_add(1))
            .unwrap_or(1);
        let prev_view_mode = self
            .state
            .disk_usage
            .as_ref()
            .map(|d| d.view_mode)
            .unwrap_or_default();
        let prev_list_tab = self
            .state
            .disk_usage
            .as_ref()
            .map(|d| d.list_tab)
            .unwrap_or_default();
        let prev_show_free = self
            .state
            .disk_usage
            .as_ref()
            .map(|d| d.show_free_space)
            .unwrap_or(false);

        let est_total = crate::core::disk_usage::query_drive_space(&path)
            .map(|(t, f)| t.saturating_sub(f))
            .or_else(|| crate::storage::folder_size::peek_cached_size(&path))
            .unwrap_or(0);
        let progress = std::sync::Arc::new(
            crate::core::disk_usage::DiskUsageScanProgress::new(est_total),
        );

        let mut new_state = DiskUsageDialogState::new(path.clone(), next_req_id);
        new_state.history = history;
        new_state.view_mode = prev_view_mode;
        new_state.list_tab = prev_list_tab;
        new_state.show_free_space = prev_show_free;
        new_state.progress = Some(progress.clone());
        new_state.win_w = f32::from(self.state.last_window_size.width).max(960.0);
        new_state.win_h = f32::from(self.state.last_window_size.height).max(640.0);
        self.state.disk_usage = Some(new_state);
        self.state.navigation.update(cx, |nav, _| {
            let tab = nav.tabs.active_tab_mut();
            if matches!(tab.target, crate::ui::views::types::ViewTarget::DiskUsage(_)) {
                tab.target = crate::ui::views::types::ViewTarget::DiskUsage(path.clone());
                tab.path = crate::core::path_util::FilesPath::new(&path);
            }
        });
        cx.notify();

        // Lightweight progress ticker so the UI shows live scanned GB, files, and ETA
        let weak_tick = cx.weak_entity();
        let mut tick_cx = cx.to_async();
        cx.foreground_executor()
            .spawn(async move {
                loop {
                    tick_cx
                        .background_executor()
                        .timer(std::time::Duration::from_millis(85))
                        .await;
                    let keep_going = weak_tick
                        .update(&mut tick_cx, |this, cx| {
                            if let Some(ref state) = this.state.disk_usage
                                && state.request_id == next_req_id
                                && state.loading
                            {
                                cx.notify();
                                true
                            } else {
                                false
                            }
                        })
                        .unwrap_or(false);
                    if !keep_going {
                        break;
                    }
                }
            })
            .detach();

        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            crate::core::disk_usage::collect_directory_usage_rich_with_progress(
                &path,
                Some(progress),
                force_rescan,
            )
        });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    if let Some(ref mut state) = this.state.disk_usage
                        && state.request_id == next_req_id
                    {
                        state.apply_scan_result(res);
                        cx.notify();
                    }
                });
            })
            .detach();
    }

    /// Force a fresh uncached rescan of the current Disk Usage folder.
    pub fn disk_usage_force_rescan(&mut self, cx: &mut Context<Self>) {
        let info = self
            .state
            .disk_usage
            .as_ref()
            .map(|s| (s.root_path.clone(), s.history.clone()));
        if let Some((path, history)) = info {
            self.start_disk_usage_scan_opts(path, history, true, cx);
        }
    }

    /// Open the WizTree-style Disk Usage Analyzer in a **new tab**, or drill down if already on a Disk Usage tab.
    pub fn open_disk_usage_analyzer(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if matches!(
            self.state.main_view.target,
            crate::ui::views::types::ViewTarget::DiskUsage(_)
        ) {
            let history = match &self.state.disk_usage {
                Some(state) => {
                    let mut h = state.history.clone();
                    if state.root_path != path {
                        h.push(state.root_path.clone());
                    }
                    h
                }
                None => Vec::new(),
            };
            self.state.main_view.target =
                crate::ui::views::types::ViewTarget::DiskUsage(path.clone());
            self.state.nav_bar.update_path(crate::core::path_util::FilesPath::new(&path));
            self.start_disk_usage_scan(path, history, cx);
        } else {
            self.open_disk_usage_tab(path, cx);
        }
    }

    pub fn disk_usage_drill_up(&mut self, cx: &mut Context<Self>) {
        let parent = self
            .state
            .disk_usage
            .as_ref()
            .and_then(|s| s.root_path.parent().map(|p| p.to_path_buf()));
        if let Some(p) = parent {
            self.open_disk_usage_analyzer(p, cx);
        }
    }

    pub fn disk_usage_navigate_back(&mut self, cx: &mut Context<Self>) {
        let popped = self
            .state
            .disk_usage
            .as_mut()
            .map(|s| (s.history.pop(), s.history.clone()));
        if let Some((Some(prev), remaining_history)) = popped {
            self.state.main_view.target =
                crate::ui::views::types::ViewTarget::DiskUsage(prev.clone());
            self.state.nav_bar.update_path(crate::core::path_util::FilesPath::new(&prev));
            self.start_disk_usage_scan(prev, remaining_history, cx);
        }
    }

    pub fn disk_usage_hover_item(
        &mut self,
        idx: Option<usize>,
        node: Option<crate::core::disk_usage::TreemapNode>,
        cx: &mut Context<Self>,
    ) {
        if let Some(ref mut state) = self.state.disk_usage {
            let changed = state.hovered_index != idx
                || state.hovered_node.as_ref().map(|n| &n.path) != node.as_ref().map(|n| &n.path);
            if changed {
                state.hovered_index = idx;
                state.hovered_node = node;
                cx.notify();
            }
        }
    }

    /// Restore hover details to `fallback` (e.g. parent folder) only if the cursor just left `leaving_path`.
    pub fn disk_usage_hover_leave_child(
        &mut self,
        leaving_path: &std::path::Path,
        fallback_idx: usize,
        fallback_node: crate::core::disk_usage::TreemapNode,
        cx: &mut Context<Self>,
    ) {
        if let Some(ref mut state) = self.state.disk_usage
            && state
                .hovered_node
                .as_ref()
                .is_some_and(|n| n.path == leaving_path)
        {
            state.hovered_index = Some(fallback_idx);
            state.hovered_node = Some(fallback_node);
            cx.notify();
        }
    }

    pub fn disk_usage_select_index(&mut self, idx: usize, cx: &mut Context<Self>) {
        if let Some(ref mut state) = self.state.disk_usage {
            state.selected_paths.clear();
            if let Some(n) = state.nodes.get(idx)
                && !n.is_free_space
            {
                state.selected_paths.insert(n.path.clone());
            }
            state.selected_index = Some(idx);
            state.selected_node = state.nodes.get(idx).cloned();
            cx.notify();
        }
    }

    pub fn disk_usage_select_node(
        &mut self,
        node: crate::core::disk_usage::TreemapNode,
        cx: &mut Context<Self>,
    ) {
        if let Some(ref mut state) = self.state.disk_usage {
            state.selected_paths.clear();
            if !node.is_free_space {
                state.selected_paths.insert(node.path.clone());
            }
            state.selected_index = None;
            state.selected_node = Some(node);
            cx.notify();
        }
    }

    /// Toggle `path` in Ctrl+Click multi-selection inside the Disk Usage treemap/list.
    pub fn disk_usage_toggle_select_path(
        &mut self,
        path: PathBuf,
        node: crate::core::disk_usage::TreemapNode,
        cx: &mut Context<Self>,
    ) {
        if node.is_free_space {
            return;
        }
        if let Some(ref mut state) = self.state.disk_usage {
            if !state.selected_paths.remove(&path) {
                state.selected_paths.insert(path);
                state.selected_node = Some(node);
            }
            cx.notify();
        }
    }

    pub fn disk_usage_clear_selection(&mut self, cx: &mut Context<Self>) {
        if let Some(ref mut state) = self.state.disk_usage {
            state.selected_paths.clear();
            state.selected_index = None;
            state.selected_node = None;
            cx.notify();
        }
    }

    pub fn disk_usage_set_view_mode(
        &mut self,
        mode: crate::ui::components::dialogs::disk_usage_dialog::DiskUsageViewMode,
        cx: &mut Context<Self>,
    ) {
        if let Some(ref mut state) = self.state.disk_usage {
            state.view_mode = mode;
            cx.notify();
        }
    }

    pub fn disk_usage_set_list_tab(
        &mut self,
        tab: crate::ui::components::dialogs::disk_usage_dialog::DiskUsageListTab,
        cx: &mut Context<Self>,
    ) {
        if let Some(ref mut state) = self.state.disk_usage {
            state.list_tab = tab;
            cx.notify();
        }
    }

    pub fn disk_usage_set_filter_extension(
        &mut self,
        ext: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if let Some(ref mut state) = self.state.disk_usage {
            state.filter_extension = ext;
            cx.notify();
        }
    }

    pub fn disk_usage_toggle_free_space(&mut self, cx: &mut Context<Self>) {
        if let Some(ref mut state) = self.state.disk_usage {
            state.show_free_space = !state.show_free_space;
            cx.notify();
        }
    }

    pub fn disk_usage_trash_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        let Some(root_to_refresh) = self.state.disk_usage.as_ref().map(|s| s.root_path.clone())
        else {
            return;
        };
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let count = paths.len();
        let bg = cx.background_executor().spawn(async move {
            let mut errs = Vec::new();
            for p in paths {
                if let Err(e) = trash::delete(&p) {
                    errs.push(e.to_string());
                }
            }
            errs
        });
        cx.foreground_executor()
            .spawn(async move {
                let errs = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    if errs.is_empty() {
                        this.push_toast(
                            format!("Moved {count} item(s) to Recycle Bin / Trash."),
                            ToastSeverity::Info,
                            cx,
                        );
                    } else {
                        this.push_toast(
                            format!("{} item(s) failed to trash: {}", errs.len(), errs[0]),
                            ToastSeverity::Error,
                            cx,
                        );
                    }
                    this.start_disk_usage_scan_opts(root_to_refresh, Vec::new(), true, cx);
                    this.refresh(cx);
                });
            })
            .detach();
    }

    pub fn disk_usage_trash_item(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.disk_usage_trash_paths(vec![path], cx);
    }

    /// Open the Filee-style cursor-centered 2-level Radial "Donut" Dial for `paths`.
    pub fn open_radial_dial(&mut self, center: Point<Pixels>, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let nodes = crate::core::file_tools::radial_menu_for_paths(&paths);
        if nodes.is_empty() {
            self.push_toast(
                "No local convert/tool actions available for the selected item(s).",
                ToastSeverity::Info,
                cx,
            );
            return;
        }
        self.state.active_dialog = None;
        self.state.radial_dial = Some(RadialDialState::new(center, paths, nodes));
        cx.notify();
    }

    pub fn radial_dial_enter_submenu(
        &mut self,
        title: String,
        children: Vec<crate::core::file_tools::ToolMenuEntry>,
        cx: &mut Context<Self>,
    ) {
        if let Some(ref mut dial) = self.state.radial_dial {
            dial.active_submenu = Some((title, children));
            dial.hovered_index = None;
            cx.notify();
        }
    }

    pub fn radial_dial_back(&mut self, cx: &mut Context<Self>) {
        if let Some(ref mut dial) = self.state.radial_dial {
            dial.active_submenu = None;
            dial.hovered_index = None;
            cx.notify();
        }
    }

    pub fn radial_dial_set_hover(&mut self, idx: Option<usize>, cx: &mut Context<Self>) {
        if let Some(ref mut dial) = self.state.radial_dial
            && dial.hovered_index != idx
        {
            dial.hovered_index = idx;
            cx.notify();
        }
    }

    pub fn radial_dial_activate(&mut self, idx: usize, cx: &mut Context<Self>) {
        enum Pending {
            Submenu(String, Vec<crate::core::file_tools::ToolMenuEntry>),
            Action(Vec<PathBuf>, FileToolAction, bool),
            None,
        }
        let pending = match self.state.radial_dial.as_ref() {
            Some(dial) => match &dial.active_submenu {
                Some((_, children)) => match children.get(idx) {
                    Some(e) => Pending::Action(dial.paths.clone(), e.action.clone(), e.needs_dialog),
                    None => Pending::None,
                },
                None => match dial.root_nodes.get(idx) {
                    Some(crate::core::file_tools::RadialNode::Submenu {
                        label, children, ..
                    }) => Pending::Submenu(label.clone(), children.clone()),
                    Some(crate::core::file_tools::RadialNode::Action(e)) => {
                        Pending::Action(dial.paths.clone(), e.action.clone(), e.needs_dialog)
                    }
                    None => Pending::None,
                },
            },
            None => Pending::None,
        };
        match pending {
            Pending::Submenu(title, children) => self.radial_dial_enter_submenu(title, children, cx),
            Pending::Action(paths, action, needs_dialog) => {
                self.state.radial_dial = None;
                if needs_dialog {
                    self.open_file_tools_dialog(paths, action, cx);
                } else {
                    self.run_file_tool_action(paths, action, cx);
                }
            }
            Pending::None => {}
        }
    }

    /// Open the Filee parameter popover for a tool that needs user options.
    pub fn open_file_tools_dialog(
        &mut self,
        paths: Vec<PathBuf>,
        action: FileToolAction,
        cx: &mut Context<Self>,
    ) {
        self.state.radial_dial = None;
        self.state.active_dialog = Some(DialogType::FileTools {
            state: Box::new(FileToolsDialogState::new(paths, action)),
        });
        cx.notify();
    }

    pub fn update_file_tools_dialog(
        &mut self,
        f: impl FnOnce(&mut FileToolsDialogState),
        cx: &mut Context<Self>,
    ) {
        if let Some(DialogType::FileTools { ref mut state }) = self.state.active_dialog {
            f(state);
            cx.notify();
        }
    }

    /// Open the `hash-checker`-style multi-digest checksum verifier for `path`.
    pub fn open_hash_checker(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        use crate::ui::components::dialogs::hash_checker_dialog::HashCheckerDialogState;
        let next_req_id = match &self.state.active_dialog {
            Some(DialogType::HashChecker { state }) => state.request_id.wrapping_add(1),
            _ => 1u64,
        };
        self.state.active_dialog = Some(DialogType::HashChecker {
            state: Box::new(HashCheckerDialogState::new(path.clone(), next_req_id)),
        });
        cx.notify();

        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            let cancel = std::sync::atomic::AtomicBool::new(false);
            crate::core::hash_checker::compute_all_hashes(&path, &cancel)
        });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    if let Some(DialogType::HashChecker { ref mut state }) =
                        this.state.active_dialog
                        && state.request_id == next_req_id
                    {
                        state.loading = false;
                        match res {
                            Ok(report) => state.report = Some(report),
                            Err(e) => state.error = Some(e.to_string()),
                        }
                        cx.notify();
                    }
                });
            })
            .detach();
    }

    /// Execute a Filee-style local file tool action off the UI thread with Status Center feedback.
    pub fn run_file_tool_action(
        &mut self,
        paths: Vec<PathBuf>,
        action: FileToolAction,
        cx: &mut Context<Self>,
    ) {
        let progress_engine = self.state.progress_engine.clone();
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();

        let input_bytes: u64 = paths
            .iter()
            .filter_map(|p| std::fs::metadata(p).ok().map(|m| m.len()))
            .sum();

        cx.foreground_executor()
            .spawn(async move {
                use crate::core::progress::OpKind;
                let job_id = progress_engine
                    .start_job("Running local file tool…".to_string(), OpKind::Copy)
                    .await;
                let bg_res = async_cx
                    .background_executor()
                    .spawn(async move {
                        crate::core::file_tools::execute_tool_action(&paths, &action)
                    })
                    .await;

                match bg_res {
                    Ok(outputs) => {
                        progress_engine.complete_job(job_id).await;
                        let out_bytes: u64 = outputs
                            .iter()
                            .filter_map(|p| std::fs::metadata(p).ok().map(|m| m.len()))
                            .sum();
                        let base = if outputs.len() == 1 {
                            let name = outputs[0]
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_else(|| "output".to_string());
                            format!("Created {name}")
                        } else {
                            format!("Created {} output files", outputs.len())
                        };
                        let summary = if input_bytes > 0 && out_bytes > 0 && out_bytes < input_bytes
                        {
                            let pct = ((1.0 - (out_bytes as f64 / input_bytes as f64)) * 100.0)
                                .round() as u32;
                            format!(
                                "{base} ({} → {}, -{pct}%)",
                                crate::ui::views::helpers::format_size(input_bytes),
                                crate::ui::views::helpers::format_size(out_bytes),
                            )
                        } else {
                            base
                        };
                        let _ = weak.update(&mut async_cx, |this, cx| {
                            this.push_toast(summary, ToastSeverity::Success, cx);
                            this.refresh(cx);
                        });
                    }
                    Err(e) => {
                        let msg = e.to_string();
                        progress_engine.fail_job(job_id, msg.clone()).await;
                        let _ = weak.update(&mut async_cx, |this, cx| {
                            this.push_toast(msg, ToastSeverity::Warning, cx);
                        });
                    }
                }
            })
            .detach();
    }

    /// Open the side-by-side 2-file text diff modal and compute `files_core::file_diff::diff_files` off-thread.
    pub fn open_file_diff(
        &mut self,
        left_path: PathBuf,
        right_path: PathBuf,
        cx: &mut Context<Self>,
    ) {
        self.state.active_dialog = Some(crate::ui::components::dialogs::DialogType::FileDiff {
            left_path: left_path.clone(),
            right_path: right_path.clone(),
            result: None,
            error: None,
            loading: true,
        });
        cx.notify();

        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            files_core::file_diff::diff_files(&left_path, &right_path)
        });
        cx.foreground_executor()
            .spawn(async move {
                let outcome = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    if let Some(crate::ui::components::dialogs::DialogType::FileDiff {
                        ref mut result,
                        ref mut error,
                        ref mut loading,
                        ..
                    }) = this.state.active_dialog
                    {
                        *loading = false;
                        match outcome {
                            Ok(diff) => *result = Some(diff),
                            Err(e) => *error = Some(e.to_string()),
                        }
                        cx.notify();
                    }
                });
            })
            .detach();
    }

    /// Flatten a folder's nested contents into the root folder off-thread (`FolderFlattenService`).
    pub fn flatten_folder_action(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            let fp = crate::core::path_util::FilesPath::from(folder);
            crate::core::transfer::io_handle()
                .block_on(files_core::flatten::FolderFlattenService::flatten(&fp))
        });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    match res {
                        Ok(()) => {
                            this.push_toast(
                                "Folder flattened successfully".to_string(),
                                ToastSeverity::Success,
                                cx,
                            );
                            this.refresh(cx);
                        }
                        Err(e) => {
                            this.push_toast(
                                format!("Flatten failed: {e}"),
                                ToastSeverity::Warning,
                                cx,
                            );
                        }
                    }
                });
            })
            .detach();
    }

    /// Probe availability of Spec 05 local AI runtimes (`ffmpeg`, `llama-server`, ONNX sidecar).
    pub fn probe_semantic_runtimes(&mut self, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            let mut ffmpeg_probe = std::process::Command::new("ffmpeg");
            ffmpeg_probe
                .arg("-version")
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                ffmpeg_probe.creation_flags(0x0800_0000);
            }
            let has_ffmpeg = ffmpeg_probe
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            let check_port = |port: u16| -> bool {
                std::net::TcpStream::connect_timeout(
                    &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
                    std::time::Duration::from_millis(120),
                )
                .is_ok()
            };
            let llama_online = check_port(8080);
            let onnx_online = check_port(8091);
            format!(
                "Tier 1 FTS5: ready • ffmpeg: {} • llama-server: {} • ONNX sidecar: {}",
                if has_ffmpeg { "ok" } else { "missing" },
                if llama_online { "online" } else { "offline" },
                if onnx_online { "online" } else { "offline" }
            )
        });
        cx.foreground_executor()
            .spawn(async move {
                let summary = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    this.push_toast(summary, ToastSeverity::Info, cx);
                });
            })
            .detach();
    }

    /// Calculate sizes for every folder in the active pane on demand, stopping immediately if
    /// the user navigates away (cooperative `CancelGuard`, mirroring `Files-community/CalculateFolderSizeAction.cs`).
    pub fn calculate_folder_sizes_on_demand(&mut self, cx: &mut Context<Self>) {
        let pane_focus = self.state.active_pane_focus();
        let is_secondary = matches!(
            pane_focus,
            crate::core::navigation_manager::PaneFocus::Secondary
        );
        let cancel_token = if is_secondary {
            self.state.nav_cancel_guard_secondary.token()
        } else {
            self.state.nav_cancel_guard.token()
        };
        let folders: Vec<(usize, std::path::PathBuf)> = self
            .state
            .pane_view(pane_focus)
            .items
            .iter()
            .enumerate()
            .filter(|(_, it)| matches!(it.file_type, crate::storage::storage::FileType::Directory))
            .map(|(i, it)| (i, it.path.as_path().to_path_buf()))
            .collect();
        if folders.is_empty() {
            return;
        }
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            let mut results = Vec::new();
            for (idx, path) in folders {
                if cancel_token.is_cancelled() {
                    break;
                }
                let size = crate::storage::folder_size::compute_and_store(&path);
                results.push((idx, path, size));
            }
            results
        });
        cx.foreground_executor()
            .spawn(async move {
                let computed = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    let count = computed.len();
                    if count == 0 {
                        return;
                    }
                    let view = this.state.pane_view_mut(pane_focus);
                    for (idx, path, size) in computed {
                        if let Some(item) = view.items.get_mut(idx)
                            && item.path.as_path() == path.as_path()
                        {
                            item.size = size;
                        }
                    }
                    view.bump_items_revision();
                    let updated = view.items.clone();
                    this.state.pane_file_items(pane_focus).update(cx, |m, _| {
                        m.items = updated;
                    });
                    this.push_toast(
                        format!("Calculated sizes for {count} folder(s)"),
                        ToastSeverity::Info,
                        cx,
                    );
                    cx.notify();
                });
            })
            .detach();
    }

    /// Initialize a new Git repository in the active pane's current folder (`git init`).
    pub fn git_init_current_folder(&mut self, cx: &mut Context<Self>) {
        let dir = self.state.active_view().primary_path.as_path().to_path_buf();
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            git2::Repository::init(&dir).map(|_| dir)
        });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| match res {
                    Ok(_) => {
                        this.push_toast(
                            "Initialized Git repository".to_string(),
                            ToastSeverity::Success,
                            cx,
                        );
                        this.refresh(cx);
                    }
                    Err(e) => this.push_toast(
                        format!("git init failed: {e}"),
                        ToastSeverity::Warning,
                        cx,
                    ),
                });
            })
            .detach();
    }

    /// One-click Git Sync (`pull` then `push`) in the current repository.
    pub fn git_sync_current_folder(&mut self, cx: &mut Context<Self>) {
        self.run_git_sync_action("pull", cx);
        self.run_git_sync_action("push", cx);
    }

    /// Toggle read-only Branch View (`Ctrl+B`): recursively flattens all nested files
    /// from the current directory into the active view without touching the filesystem.
    pub fn toggle_branch_view(&mut self, cx: &mut Context<Self>) {
        let pane_focus = self.state.active_pane_focus();
        let currently_active = self.state.pane_view(pane_focus).branch_view_active;
        let root_fp = self.state.pane_view(pane_focus).primary_path.clone();

        if currently_active {
            self.state.pane_view_mut(pane_focus).branch_view_active = false;
            self.refresh(cx);
            self.push_toast(
                "Exited Branch View".to_string(),
                crate::ui::components::status_center::ToastSeverity::Info,
                cx,
            );
            return;
        }

        let root = root_fp.as_path().to_path_buf();
        if !root.is_dir() {
            self.push_toast(
                "Branch View is only available for local folders".to_string(),
                crate::ui::components::status_center::ToastSeverity::Warning,
                cx,
            );
            return;
        }

        let cancel_token = self.state.nav_cancel_guard.token();
        self.state.pane_view_mut(pane_focus).branch_view_active = true;
        self.state.pane_view_mut(pane_focus).loading = true;
        cx.notify();

        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            const MAX_ITEMS: usize = 25_000;
            let mut items = Vec::new();
            let mut truncated = false;
            for entry in walkdir::WalkDir::new(&root)
                .follow_links(false)
                .into_iter()
                .filter_map(Result::ok)
            {
                if cancel_token.is_cancelled() {
                    return None;
                }
                if !entry.file_type().is_file() {
                    continue;
                }
                if items.len() >= MAX_ITEMS {
                    truncated = true;
                    break;
                }
                let p = entry.path().to_path_buf();
                let meta = entry.metadata().ok();
                let name = p
                    .strip_prefix(&root)
                    .map(|r| r.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_else(|_| {
                        p.file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default()
                    });
                items.push(crate::domain::metadata::FileItem {
                    name,
                    path: crate::core::path_util::FilesPath::from(p),
                    file_type: crate::storage::storage::FileType::File,
                    size: meta.as_ref().map(|m| m.len()).unwrap_or(0),
                    is_hidden: false,
                    is_system: false,
                    modified: meta.as_ref().and_then(|m| m.modified().ok()),
                    created: meta.as_ref().and_then(|m| m.created().ok()),
                    tags: Vec::new(),
                    cloud_status: Default::default(),
                });
            }
            items.sort_by(|a, b| crate::ui::views::helpers::natural_cmp(&a.name, &b.name));
            Some((items, truncated))
        });

        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    let view = this.state.pane_view_mut(pane_focus);
                    view.loading = false;
                    let Some((items, truncated)) = res else {
                        return;
                    };
                    if !view.branch_view_active {
                        return;
                    }
                    let count = items.len();
                    view.items = items;
                    view.selected_indices.clear();
                    view.bump_items_revision();
                    let msg = if truncated {
                        format!("Branch View: {count} files (capped at 25,000)")
                    } else {
                        format!("Branch View: {count} files")
                    };
                    this.push_toast(
                        msg,
                        crate::ui::components::status_center::ToastSeverity::Info,
                        cx,
                    );
                    cx.notify();
                });
            })
            .detach();
    }

    /// Open the recursive directory comparison & non-destructive Folder Sync modal.
    pub fn open_folder_sync(
        &mut self,
        left_dir: std::path::PathBuf,
        right_dir: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        self.state.active_dialog = Some(DialogType::FolderSync {
            left_dir: left_dir.clone(),
            right_dir: right_dir.clone(),
            report: None,
            summary: None,
            error: None,
            loading: true,
            syncing: false,
        });
        cx.notify();

        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            files_core::folder_sync::compare_directories(&left_dir, &right_dir, 10_000)
        });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    if let Some(DialogType::FolderSync {
                        ref mut report,
                        ref mut error,
                        ref mut loading,
                        ..
                    }) = this.state.active_dialog
                    {
                        *loading = false;
                        match res {
                            Ok(r) => {
                                *report = Some(r);
                                *error = None;
                            }
                            Err(e) => {
                                *error = Some(e);
                            }
                        }
                        cx.notify();
                    }
                });
            })
            .detach();
    }

    /// Execute a non-destructive folder sync (or dry-run preview) off-thread for the FolderSync dialog.
    pub fn run_folder_sync(
        &mut self,
        direction: files_core::folder_sync::SyncDirection,
        cx: &mut Context<Self>,
    ) {
        self.run_folder_sync_inner(direction, false, cx);
    }

    /// Run a non-mutating dry-run preview for the currently open FolderSync dialog.
    pub fn preview_folder_sync(
        &mut self,
        direction: files_core::folder_sync::SyncDirection,
        cx: &mut Context<Self>,
    ) {
        self.run_folder_sync_inner(direction, true, cx);
    }

    fn run_folder_sync_inner(
        &mut self,
        direction: files_core::folder_sync::SyncDirection,
        dry_run: bool,
        cx: &mut Context<Self>,
    ) {
        let (left_dir, right_dir, report_clone) = match &mut self.state.active_dialog {
            Some(DialogType::FolderSync {
                left_dir,
                right_dir,
                report: Some(rep),
                syncing,
                ..
            }) => {
                if *syncing {
                    return;
                }
                *syncing = true;
                (left_dir.clone(), right_dir.clone(), rep.clone())
            }
            _ => return,
        };
        cx.notify();

        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            let summary = files_core::folder_sync::execute_sync(
                &left_dir,
                &right_dir,
                &report_clone,
                direction,
                dry_run,
            );
            let refreshed = if dry_run {
                None
            } else {
                Some(files_core::folder_sync::compare_directories(
                    &left_dir, &right_dir, 10_000,
                ))
            };
            (summary, refreshed)
        });
        cx.foreground_executor()
            .spawn(async move {
                let (exec_summary, refreshed) = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    if let Some(DialogType::FolderSync {
                        ref mut report,
                        ref mut summary,
                        ref mut error,
                        ref mut syncing,
                        ..
                    }) = this.state.active_dialog
                    {
                        *syncing = false;
                        *summary = Some(exec_summary.clone());
                        if let Some(ref_res) = refreshed {
                            match ref_res {
                                Ok(r) => *report = Some(r),
                                Err(e) => *error = Some(e),
                            }
                        }
                    }
                    if !dry_run {
                        this.refresh(cx);
                    }
                    let msg = if dry_run {
                        format!(
                            "Dry run preview: {} to copy, {} to update, {} skipped",
                            exec_summary.copied, exec_summary.updated, exec_summary.skipped
                        )
                    } else {
                        format!(
                            "Folder sync complete: {} copied, {} updated, {} error(s)",
                            exec_summary.copied,
                            exec_summary.updated,
                            exec_summary.errors.len()
                        )
                    };
                    this.push_toast(
                        msg,
                        if exec_summary.errors.is_empty() {
                            crate::ui::components::status_center::ToastSeverity::Info
                        } else {
                            crate::ui::components::status_center::ToastSeverity::Warning
                        },
                        cx,
                    );
                    cx.notify();
                });
            })
            .detach();
    }

    /// Add currently selected items to a persistent virtual collection (drop stack).
    pub fn add_selected_to_collection(&mut self, name: String, cx: &mut Context<Self>) {
        let view = self.state.active_view();
        let selected_paths: Vec<String> = view
            .selected_indices
            .iter()
            .filter_map(|&idx| view.items.get(idx))
            .map(|item| item.path.to_string_lossy().into_owned())
            .collect();
        if selected_paths.is_empty() {
            return;
        }

        let mut added = 0usize;
        let settings = self.state.settings.clone();
        let col_name = name.clone();
        settings.update(cx, |s, _cx| {
            let entry = s.config.collections.entry(col_name).or_default();
            for p in selected_paths {
                if !entry.contains(&p) {
                    entry.push(p);
                    added += 1;
                }
            }
            let _ = s.config.save();
        });
        self.push_toast(
            format!("Added {added} item(s) to \"{name}\""),
            crate::ui::components::status_center::ToastSeverity::Info,
            cx,
        );
        cx.notify();
    }

    /// Display all existing items from a named virtual collection in the active pane.
    pub fn open_collection(&mut self, name: String, cx: &mut Context<Self>) {
        let raw_paths = self
            .state
            .settings
            .read(cx)
            .config
            .collections
            .get(&name)
            .cloned()
            .unwrap_or_default();
        let pane_focus = self.state.active_pane_focus();
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            let mut items = Vec::new();
            for raw in raw_paths {
                let p = std::path::PathBuf::from(&raw);
                let Ok(meta) = std::fs::metadata(&p) else {
                    continue;
                };
                let fname = p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| raw.clone());
                items.push(crate::domain::metadata::FileItem {
                    name: fname,
                    path: crate::core::path_util::FilesPath::from(p),
                    file_type: if meta.is_dir() {
                        crate::storage::storage::FileType::Directory
                    } else {
                        crate::storage::storage::FileType::File
                    },
                    size: if meta.is_dir() { 0 } else { meta.len() },
                    is_hidden: false,
                    is_system: false,
                    modified: meta.modified().ok(),
                    created: meta.created().ok(),
                    tags: Vec::new(),
                    cloud_status: Default::default(),
                });
            }
            items
        });
        cx.foreground_executor()
            .spawn(async move {
                let items = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    let count = items.len();
                    let view = this.state.pane_view_mut(pane_focus);
                    view.items = items;
                    view.selected_indices.clear();
                    view.bump_items_revision();
                    this.push_toast(
                        format!("Collection \"{name}\": {count} item(s)"),
                        crate::ui::components::status_center::ToastSeverity::Info,
                        cx,
                    );
                    cx.notify();
                });
            })
            .detach();
    }

    /// Clear all paths from a named virtual collection (drop stack).
    pub fn clear_collection(&mut self, name: String, cx: &mut Context<Self>) {
        let settings = self.state.settings.clone();
        let col_name = name.clone();
        settings.update(cx, |s, _cx| {
            s.config.collections.remove(&col_name);
            let _ = s.config.save();
        });
        self.push_toast(
            format!("Cleared collection \"{name}\""),
            crate::ui::components::status_center::ToastSeverity::Info,
            cx,
        );
        cx.notify();
    }

    /// Toggle the embedded F4 tracking terminal/command drawer (lazy-spawns `portable-pty`).
    pub fn toggle_terminal_drawer(&mut self, cx: &mut Context<Self>) {
        self.state.terminal_drawer_open = !self.state.terminal_drawer_open;
        self.state.terminal_drawer_focused = self.state.terminal_drawer_open;
        if self.state.terminal_drawer_open {
            if self.state.pty_session.is_none() {
                let cwd = self.state.active_view().primary_path.as_path().to_path_buf();
                match crate::core::pty_terminal::PtyTerminalSession::spawn(&cwd) {
                    Ok(sess) => {
                        self.state.pty_session = Some(sess);
                    }
                    Err(e) => {
                        tracing::warn!("PTY spawn unavailable, falling back to command runner: {e}");
                    }
                }
            }
            // Event-driven 60 ms watcher replaces unconditional 165 Hz idle spin.
            if self.state.pty_session.is_some() {
                let weak = cx.weak_entity();
                let mut async_cx = cx.to_async();
                let bg_exec = cx.background_executor().clone();
                cx.foreground_executor()
                    .spawn(async move {
                        let mut last_ver = u64::MAX;
                        loop {
                            bg_exec.timer(std::time::Duration::from_millis(60)).await;
                            let keep_going = weak
                                .update(&mut async_cx, |this, cx| {
                                    if !this.state.terminal_drawer_open {
                                        return false;
                                    }
                                    if let Some(ref pty) = this.state.pty_session {
                                        let v = pty.version();
                                        if v != last_ver {
                                            last_ver = v;
                                            cx.notify();
                                        }
                                        true
                                    } else {
                                        false
                                    }
                                })
                                .unwrap_or(false);
                            if !keep_going {
                                break;
                            }
                        }
                    })
                    .detach();
            }
        }
        cx.notify();
    }

    /// Execute a command typed into the F4 tracking terminal drawer inside the active pane's cwd.
    pub fn execute_terminal_drawer_command(&mut self, cx: &mut Context<Self>) {
        let cmd = self.state.terminal_input.text.trim().to_string();
        if cmd.is_empty() {
            return;
        }
        self.state.terminal_input.clear();
        if let Some(ref mut pty) = self.state.pty_session {
            match pty.write_line(&cmd) {
                Ok(()) => {
                    cx.notify();
                    return;
                }
                Err(e) => {
                    tracing::warn!("PTY write failed, falling back to one-shot runner: {e}");
                }
            }
        }
        let cwd = self.state.active_view().primary_path.as_path().to_path_buf();
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let cmd_bg = cmd.clone();
        let bg = cx.background_executor().spawn(async move {
            #[cfg(windows)]
            let output_res = {
                use std::os::windows::process::CommandExt;
                const CREATE_NO_WINDOW: u32 = 0x08000000;
                std::process::Command::new("powershell")
                    .args(["-NoProfile", "-Command", &cmd_bg])
                    .current_dir(&cwd)
                    .creation_flags(CREATE_NO_WINDOW)
                    .output()
            };
            #[cfg(not(windows))]
            let output_res = std::process::Command::new("sh")
                .args(["-c", &cmd_bg])
                .current_dir(&cwd)
                .output();

            match output_res {
                Ok(out) => {
                    let stdout = String::from_utf8_lossy(&out.stdout);
                    let stderr = String::from_utf8_lossy(&out.stderr);
                    let mut combined = String::new();
                    if !stdout.trim().is_empty() {
                        combined.push_str(stdout.trim_end());
                    }
                    if !stderr.trim().is_empty() {
                        if !combined.is_empty() {
                            combined.push('\n');
                        }
                        combined.push_str(stderr.trim_end());
                    }
                    (combined, !out.status.success())
                }
                Err(e) => (format!("Failed to execute command: {e}"), true),
            }
        });

        cx.foreground_executor()
            .spawn(async move {
                let (output, is_err) = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    this.state.terminal_history.push((cmd, output, is_err));
                    if this.state.terminal_history.len() > 100 {
                        let excess = this.state.terminal_history.len() - 100;
                        this.state.terminal_history.drain(0..excess);
                    }
                    this.refresh(cx);
                    cx.notify();
                });
            })
            .detach();
    }

    /// Open the PIN-authenticated LAN P2P Drop Share dialog for an optional file.
    pub fn open_lan_share_dialog(
        &mut self,
        file_path: Option<std::path::PathBuf>,
        cx: &mut Context<Self>,
    ) {
        self.state.active_dialog = Some(DialogType::LanShare {
            file_path,
            peer_input: crate::ui::components::text_input::TextInputState::new(""),
            pin_input: crate::ui::components::text_input::TextInputState::new(""),
            active_field: 0,
            listen_port: None,
            listen_pin: None,
            status: None,
            busy: false,
        });
        cx.notify();
    }

    /// Send the file selected in `DialogType::LanShare` to the peer `ip:port` off-thread.
    pub fn send_lan_drop_action(&mut self, cx: &mut Context<Self>) {
        let (file_path, peer, pin) = match &mut self.state.active_dialog {
            Some(DialogType::LanShare {
                file_path: Some(fp),
                peer_input,
                pin_input,
                status,
                busy,
                ..
            }) => {
                if *busy {
                    return;
                }
                let peer = peer_input.text.trim().to_string();
                let pin = pin_input.text.trim().to_string();
                if peer.is_empty() || pin.is_empty() {
                    *status = Some("Enter both peer address and pairing PIN".to_string());
                    cx.notify();
                    return;
                }
                *busy = true;
                *status = Some(format!("Sending to {peer}..."));
                (fp.clone(), peer, pin)
            }
            _ => return,
        };
        cx.notify();

        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            files_core::lan_drop::send_file_to_peer(&peer, &pin, &file_path)
        });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    if let Some(DialogType::LanShare {
                        ref mut status,
                        ref mut busy,
                        ..
                    }) = this.state.active_dialog
                    {
                        *busy = false;
                        *status = Some(match res {
                            Ok(bytes) => format!("Sent {bytes} bytes successfully"),
                            Err(e) => format!("Send failed: {e}"),
                        });
                    }
                    cx.notify();
                });
            })
            .detach();
    }

    /// Scan the local network for peers advertising a `LanDropReceiver` via UDP beacon.
    pub fn scan_lan_peers_action(&mut self, cx: &mut Context<Self>) {
        if let Some(DialogType::LanShare {
            ref mut status,
            ref mut busy,
            ..
        }) = self.state.active_dialog
        {
            *busy = true;
            *status = Some("Scanning LAN for peers...".to_string());
            cx.notify();
        }
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            files_core::lan_drop::discover_lan_peers(std::time::Duration::from_millis(900))
        });
        cx.foreground_executor()
            .spawn(async move {
                let peers = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    if let Some(DialogType::LanShare {
                        ref mut status,
                        ref mut busy,
                        ref mut peer_input,
                        ..
                    }) = this.state.active_dialog
                    {
                        *busy = false;
                        if let Some(first) = peers.first() {
                            if peer_input.text.trim().is_empty() {
                                peer_input.set_text(format!("{}:{}", first.host, first.port));
                            }
                            let summary = peers
                                .iter()
                                .map(|p| format!("{} ({}:{})", p.device_name, p.host, p.port))
                                .collect::<Vec<_>>()
                                .join(", ");
                            *status = Some(format!("Found: {summary}"));
                        } else {
                            *status = Some("No LAN Drop peers found yet".to_string());
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
    }

    /// Start a single-shot PIN-protected LAN Drop receiver saving into the active directory.
    pub fn start_lan_drop_receiver_action(&mut self, cx: &mut Context<Self>) {
        let dest_dir = self.state.active_view().primary_path.as_path().to_path_buf();
        let pin = files_core::lan_drop::generate_pairing_pin();
        let rx = match files_core::lan_drop::LanDropReceiver::bind_ephemeral(pin.clone()) {
            Ok(r) => {
                let port = r.local_port();
                let host = std::env::var("COMPUTERNAME")
                    .or_else(|_| std::env::var("HOSTNAME"))
                    .unwrap_or_else(|_| "Files-Rust".to_string());
                std::thread::spawn(move || {
                    let _ = files_core::lan_drop::broadcast_peer_announcement(port, &host);
                });
                r
            }
            Err(e) => {
                if let Some(DialogType::LanShare { ref mut status, .. }) =
                    self.state.active_dialog
                {
                    *status = Some(e);
                    cx.notify();
                }
                return;
            }
        };
        let port = rx.local_port();
        if let Some(DialogType::LanShare {
            ref mut listen_port,
            ref mut listen_pin,
            ref mut status,
            ref mut busy,
            ..
        }) = self.state.active_dialog
        {
            *listen_port = Some(port);
            *listen_pin = Some(pin);
            *busy = true;
            *status = Some("Waiting for incoming LAN Drop peer...".to_string());
        }
        cx.notify();

        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx
            .background_executor()
            .spawn(async move { rx.accept_one(&dest_dir) });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    if let Some(DialogType::LanShare {
                        ref mut status,
                        ref mut busy,
                        ..
                    }) = this.state.active_dialog
                    {
                        *busy = false;
                        *status = Some(match res {
                            Ok(ref info) => {
                                format!("Received {} ({} bytes)", info.file_name, info.bytes)
                            }
                            Err(ref e) => format!("Receive failed: {e}"),
                        });
                    }
                    if res.is_ok() {
                        this.refresh(cx);
                    }
                    cx.notify();
                });
            })
            .detach();
    }

    /// Persist a remote connection bookmark (and optionally save its password in OS Keychain).
    pub fn save_remote_bookmark(
        &mut self,
        name: String,
        uri: String,
        username: Option<String>,
        password: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let trimmed_uri = uri.trim().to_string();
        if trimmed_uri.is_empty() {
            return;
        }
        let bm = crate::config::config::RemoteBookmark {
            name: if name.trim().is_empty() {
                trimmed_uri.clone()
            } else {
                name.trim().to_string()
            },
            uri: trimmed_uri.clone(),
            username: username.clone(),
        };
        let settings = self.state.settings.clone();
        settings.update(cx, |s, _cx| {
            s.config.remote_bookmarks.retain(|b| b.uri != bm.uri);
            s.config.remote_bookmarks.push(bm);
            let _ = s.config.save();
        });

        #[cfg(windows)]
        if let (Some(user), Some(pass)) = (username, password)
            && !user.is_empty()
            && !pass.is_empty()
        {
            cx.background_executor()
                .spawn(async move {
                    let _ = crate::platform::windows::network_credentials_service::NetworkCredentialsService::save_credentials(
                        &trimmed_uri,
                        &user,
                        &pass,
                    )
                    .await;
                })
                .detach();
        }
        #[cfg(not(windows))]
        let _ = password;

        self.push_toast(
            "Saved remote bookmark".to_string(),
            crate::ui::components::status_center::ToastSeverity::Info,
            cx,
        );
        cx.notify();
    }

    /// Delete a saved remote connection bookmark by URI.
    pub fn delete_remote_bookmark(&mut self, uri: String, cx: &mut Context<Self>) {
        let settings = self.state.settings.clone();
        settings.update(cx, |s, _cx| {
            s.config.remote_bookmarks.retain(|b| b.uri != uri);
            let _ = s.config.save();
        });
        cx.notify();
    }
}
