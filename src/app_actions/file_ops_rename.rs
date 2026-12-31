use super::*;

impl AppWindow {
    /// Undo the last file operation (Ctrl+Z).
    /// Stack pop happens on the UI thread; the blocking filesystem mutation
    /// runs on the background executor, then the outcome is committed back
    /// on the foreground with a view refresh â€” the UI thread never blocks.
    pub fn undo(&mut self, cx: &mut Context<Self>) {
        let Some(action) = self.state.undo_redo.pop_undo_action() else {
            tracing::debug!("Nothing to undo");
            cx.notify();
            return;
        };
        let weak_entity = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().clone();
        cx.foreground_executor()
            .spawn(async move {
                // Blocking fs mutation runs on the thread pool; only Send
                // state (the action) crosses into it, and comes back with the result.
                let (action, result) =
                    bg.spawn(async move { let r = action.undo(); (action, r) }).await;
                let _ = weak_entity.update(&mut async_cx, |this, cx| {
                    match result {
                        Ok(()) => {
                            let label = action.name().to_string();
                            tracing::info!("Undo successful: {}", label);
                            this.state.undo_redo.commit_undo_success(action);
                            this.state.main_view.bump_items_revision();
                            this.state.status_center.push_notification(
                                "Undo",
                                format!("Undone: {}", label),
                                crate::ui::components::status_center::NotificationSeverity::Info,
                                None,
                            );
                            this.refresh(cx);
                            if matches!(
                                this.state.main_view.pane_type,
                                crate::ui::views::main_view::PaneType::Dual
                            ) {
                                this.refresh_secondary_pane(cx);
                            }
                        }
                        Err(e) => {
                            let msg = format!("{e}");
                            tracing::warn!("Undo failed: {}", msg);
                            this.state.undo_redo.commit_undo_failure(action);
                            this.state.status_center.push_notification(
                                "Undo failed",
                                msg,
                                crate::ui::components::status_center::NotificationSeverity::Warning,
                                None,
                            );
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
    }

    /// Redo the last undone operation (Ctrl+Y). Same off-thread pattern as [`Self::undo`].
    pub fn redo(&mut self, cx: &mut Context<Self>) {
        let Some(action) = self.state.undo_redo.pop_redo_action() else {
            tracing::debug!("Nothing to redo");
            cx.notify();
            return;
        };
        let weak_entity = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().clone();
        cx.foreground_executor()
            .spawn(async move {
                // Blocking fs mutation runs on the thread pool; only Send
                // state (the action) crosses into it, and comes back with the result.
                let (action, result) =
                    bg.spawn(async move { let r = action.execute(); (action, r) }).await;
                let _ = weak_entity.update(&mut async_cx, |this, cx| {
                    match result {
                        Ok(()) => {
                            let label = action.name().to_string();
                            tracing::info!("Redo successful: {}", label);
                            this.state.undo_redo.commit_redo_success(action);
                            this.state.main_view.bump_items_revision();
                            this.state.status_center.push_notification(
                                "Redo",
                                format!("Redone: {}", label),
                                crate::ui::components::status_center::NotificationSeverity::Info,
                                None,
                            );
                            this.refresh(cx);
                            if matches!(
                                this.state.main_view.pane_type,
                                crate::ui::views::main_view::PaneType::Dual
                            ) {
                                this.refresh_secondary_pane(cx);
                            }
                        }
                        Err(e) => {
                            let msg = format!("{e}");
                            tracing::warn!("Redo failed: {}", msg);
                            this.state.undo_redo.commit_redo_failure(action);
                            this.state.status_center.push_notification(
                                "Redo failed",
                                msg,
                                crate::ui::components::status_center::NotificationSeverity::Warning,
                                None,
                            );
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
    }

    pub fn new_folder(&mut self, cx: &mut Context<Self>) {
        self.state.active_dialog = Some(DialogType::AddItem {
            is_folder: true,
            input: crate::ui::components::text_input::TextInputState::with_text("New folder", true),
        });
        cx.notify();
    }

    pub fn new_file(&mut self, cx: &mut Context<Self>) {
        self.state.active_dialog = Some(DialogType::AddItem {
            is_folder: false,
            input: crate::ui::components::text_input::TextInputState::with_text(
                "New Text Document.txt",
                true,
            ),
        });
        cx.notify();
    }

    pub fn rename_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(&first_selected) = self.state.active_view().selected_indices.iter().next() {
            self.start_rename(first_selected, cx);
        }
    }

    #[cfg_attr(not(windows), allow(unused_variables))]
    pub fn share_selected(&mut self, cx: &mut Context<Self>) {
        let hwnd = self.state.window_hwnd;
        let selected_paths: Vec<FilesPath> = self
            .state
            .active_view()
            .selected_indices
            .iter()
            .filter_map(|&idx| self.state.active_view().items.get(idx).map(|item| item.path.clone()))
            .collect();
        if !selected_paths.is_empty() {
            #[cfg(windows)]
            {
                cx.background_executor()
                    .spawn(async move {
                        let service =
                            crate::platform::windows::share_service::ShareService::new();
                        let _ = service.share_files(hwnd, &selected_paths).await;
                    })
                    .detach();
            }
            #[cfg(not(windows))]
            {
                let _ = (hwnd, selected_paths);
                tracing::info!("Share not implemented on this platform");
            }
        }
    }

    /// Execute bulk rename with find/replace pattern
    pub fn execute_bulk_rename(&mut self, find: &str, replace: &str, cx: &mut Context<Self>) {
        if find.is_empty() {
            return;
        }

        let active_view = self.state.active_view();
        let indices: Vec<usize> = active_view.selected_indices.iter().copied().collect();
        let items: Vec<(usize, FilesPath, String)> = indices
            .iter()
            .filter_map(|&idx| {
                active_view
                    .items
                    .get(idx)
                    .map(|item| (idx, item.path.clone(), item.name.clone()))
            })
            .collect();

        // Validate target filenames and detect batch collisions before mutating disk.
        let mut items_to_rename: Vec<(std::path::PathBuf, std::path::PathBuf)> = Vec::new();
        let mut seen_targets = std::collections::HashSet::new();
        let mut skipped_invalid = 0usize;
        for (_, path, name) in &items {
            if !name.contains(find) {
                continue;
            }
            let new_name = name.replace(find, replace);
            if new_name.is_empty()
                || new_name == "."
                || new_name == ".."
                || new_name.contains('/')
                || new_name.contains('\\')
                || new_name.chars().any(|c| c.is_control())
            {
                skipped_invalid += 1;
                continue;
            }
            let Some(parent) = path.as_path().parent() else {
                continue;
            };
            let new_path = parent.join(&new_name);
            if new_path == path.as_path() || !seen_targets.insert(new_path.clone()) {
                skipped_invalid += 1;
                continue;
            }
            items_to_rename.push((path.as_path().to_path_buf(), new_path));
        }

        if items_to_rename.is_empty() {
            if skipped_invalid > 0 {
                self.push_toast(
                    "Bulk rename skipped: invalid or colliding target names".to_string(),
                    crate::ui::components::status_center::ToastSeverity::Warning,
                    cx,
                );
            }
            tracing::info!("No items match the find pattern");
            return;
        }

        // Perform renames off the UI thread
        let progress_engine = self.state.progress_engine.clone();
        let total = items_to_rename.len();
        let this_weak = cx.weak_entity();
        let mut async_cx = cx.to_async();

        cx.foreground_executor()
            .spawn(async move {
                let job_id = progress_engine
                    .start_job(
                        format!("Bulk Rename ({} files)", total),
                        crate::core::progress::OpKind::BulkRename,
                    )
                    .await;

                let (succeeded, failed) = async_cx
                    .background_executor()
                    .spawn(async move {
                        let mut ok_count = 0usize;
                        let mut err_count = 0usize;
                        for (old_path, new_path) in items_to_rename {
                            if std::fs::symlink_metadata(&new_path).is_ok() {
                                err_count += 1;
                                continue;
                            }
                            match std::fs::rename(&old_path, &new_path) {
                                Ok(_) => {
                                    ok_count += 1;
                                    tracing::info!(
                                        "Renamed: {} -> {}",
                                        old_path.display(),
                                        new_path.display()
                                    );
                                }
                                Err(e) => {
                                    err_count += 1;
                                    tracing::error!(
                                        "Failed to rename {}: {}",
                                        old_path.display(),
                                        e
                                    );
                                }
                            }
                        }
                        (ok_count, err_count)
                    })
                    .await;

                if failed > 0 {
                    progress_engine
                        .fail_job(
                            job_id,
                            format!(
                                "Bulk rename finished: {} succeeded, {} failed",
                                succeeded, failed
                            ),
                        )
                        .await;
                } else {
                    progress_engine.complete_job(job_id).await;
                }

                // Refresh the view
                this_weak
                    .update(&mut async_cx, |this, cx| {
                        this.refresh(cx);
                        if failed > 0 || skipped_invalid > 0 {
                            this.push_toast(
                                format!(
                                    "Bulk rename: {} renamed, {} failed/skipped",
                                    succeeded,
                                    failed + skipped_invalid
                                ),
                                crate::ui::components::status_center::ToastSeverity::Warning,
                                cx,
                            );
                        }
                    })
                    .ok();
            })
            .detach();

        self.close_dialog(cx);
    }

    pub fn bulk_rename(&mut self, cx: &mut Context<Self>) {
        let view = self.state.active_view();
        if view.selected_indices.is_empty() {
            return;
        }
        let mut indices: Vec<usize> = view.selected_indices.iter().cloned().collect();
        indices.sort_unstable();
        let preview_names: Vec<String> = indices
            .iter()
            .filter_map(|&idx| view.items.get(idx).map(|it| it.name.clone()))
            .collect();
        self.state.active_dialog = Some(DialogType::BulkRename {
            item_indices: indices,
            preview_names,
            find_input: crate::ui::components::text_input::TextInputState::new(""),
            replace_input: crate::ui::components::text_input::TextInputState::new(""),
            focused_field: 0,
            use_regex: false,
        });
        cx.notify();
    }

    pub fn set_bulk_rename_focus(&mut self, field: usize, cx: &mut Context<Self>) {
        if let Some(DialogType::BulkRename {
            ref mut focused_field,
            ..
        }) = self.state.active_dialog
        {
            *focused_field = field.min(1);
            cx.notify();
        }
    }

    pub fn toggle_bulk_rename_regex(&mut self, cx: &mut Context<Self>) {
        if let Some(DialogType::BulkRename {
            ref mut use_regex, ..
        }) = self.state.active_dialog
        {
            *use_regex = !*use_regex;
            cx.notify();
        }
    }

    /// Compute `(index_in_names, new_name)` pairs for Bulk Rename preview & execution.
    pub fn compute_bulk_rename_plan(
        names: &[String],
        find: &str,
        replace: &str,
        use_regex: bool,
    ) -> Result<Vec<(usize, String)>, String> {
        if find.is_empty() {
            return Ok(Vec::new());
        }
        let re = if use_regex {
            Some(regex::Regex::new(find).map_err(|e| format!("Invalid regex: {e}"))?)
        } else {
            None
        };
        let mut plan = Vec::new();
        let mut seen = std::collections::HashSet::<String>::new();
        for (idx, old_name) in names.iter().enumerate() {
            let new_name = match &re {
                Some(r) => r.replace_all(old_name, replace).into_owned(),
                None => old_name.replace(find, replace),
            };
            if new_name == *old_name {
                continue;
            }
            if new_name.is_empty()
                || new_name == "."
                || new_name == ".."
                || new_name.contains('/')
                || new_name.contains('\\')
            {
                return Err(format!("Invalid filename produced: \"{new_name}\""));
            }
            if !seen.insert(new_name.to_lowercase()) {
                return Err(format!("Collision detected: \"{new_name}\""));
            }
            plan.push((idx, new_name));
        }
        Ok(plan)
    }

    pub fn confirm_bulk_rename_dialog(&mut self, cx: &mut Context<Self>) {
        let (indices, find, replace, use_regex) = match &self.state.active_dialog {
            Some(DialogType::BulkRename {
                item_indices,
                find_input,
                replace_input,
                use_regex,
                ..
            }) => (
                item_indices.clone(),
                find_input.text.clone(),
                replace_input.text.clone(),
                *use_regex,
            ),
            _ => return,
        };
        let view = self.state.active_view();
        let entries: Vec<(FilesPath, String)> = indices
            .iter()
            .filter_map(|&idx| {
                view.items
                    .get(idx)
                    .map(|it| (it.path.clone(), it.name.clone()))
            })
            .collect();
        let names: Vec<String> = entries.iter().map(|(_, n)| n.clone()).collect();
        let plan = match Self::compute_bulk_rename_plan(&names, &find, &replace, use_regex) {
            Ok(p) if !p.is_empty() => p,
            Ok(_) => {
                self.close_dialog(cx);
                return;
            }
            Err(err) => {
                self.state.status_center.push_notification(
                    "Bulk Rename",
                    err,
                    crate::ui::components::status_center::NotificationSeverity::Error,
                    None,
                );
                cx.notify();
                return;
            }
        };

        let renames: Vec<(FilesPath, FilesPath)> = plan
            .into_iter()
            .filter_map(|(i, new_name)| {
                let old_path = &entries[i].0;
                let parent = old_path.as_path().parent()?;
                Some((old_path.clone(), FilesPath::from(parent.join(new_name))))
            })
            .collect();

        self.close_dialog(cx);
        let this_weak = cx.entity().downgrade();
        let mut async_cx = cx.to_async();
        cx.foreground_executor()
            .spawn(async move {
                let outcome = async_cx
                    .background_executor()
                    .spawn(async move {
                        let action = crate::core::undo_redo::BulkRenameAction { renames };
                        let count = action.renames.len();
                        use crate::core::undo_redo::UndoableAction;
                        action.execute().map(|()| (action, count))
                    })
                    .await;

                this_weak
                    .update(&mut async_cx, |this, cx| match outcome {
                        Ok((action, count)) => {
                            this.state.undo_redo.record_executed(Box::new(action));
                            this.state.status_center.push_notification(
                                "Bulk Rename",
                                format!("Renamed {count} item(s)"),
                                crate::ui::components::status_center::NotificationSeverity::Success,
                                None,
                            );
                            this.refresh(cx);
                        }
                        Err(err) => {
                            this.state.status_center.push_notification(
                                "Bulk Rename Failed",
                                err.to_string(),
                                crate::ui::components::status_center::NotificationSeverity::Error,
                                None,
                            );
                            cx.notify();
                        }
                    })
                    .ok();
            })
            .detach();
    }

    pub fn set_filter_text(&mut self, text: String, cx: &mut Context<Self>) {
        self.state.main_view.filter_text = text;
        cx.notify();
    }

    pub fn start_rename(&mut self, index: usize, cx: &mut Context<Self>) {
        self.commit_rename_if_active(cx);
        let name_opt = {
            let view = self.state.active_view_mut();
            if let Some(item) = view.items.get(index) {
                let name = item.name.clone();
                view.renaming_index = Some(index);
                view.rename_input =
                    crate::ui::components::text_input::TextInputState::with_text(name.clone(), true);
                Some(name)
            } else {
                None
            }
        };
        if name_opt.is_some() {
            self.state.pending_focus_main = true;
            cx.notify();
        }
    }

    /// Generate a non-colliding candidate filename such as `name (2).ext` in `parent`.
    pub fn unique_rename_candidate(parent: &std::path::Path, desired_name: &str) -> String {
        let p = std::path::Path::new(desired_name);
        let stem = p
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(desired_name);
        let ext = p.extension().and_then(|e| e.to_str());
        for counter in 2..=9999 {
            let candidate = match ext {
                Some(e) if !e.is_empty() && !desired_name.starts_with('.') => {
                    format!("{} ({}).{}", stem, counter, e)
                }
                _ => format!("{} ({})", desired_name, counter),
            };
            if std::fs::symlink_metadata(parent.join(&candidate)).is_err() {
                return candidate;
            }
        }
        format!("{}_copy", desired_name)
    }

    #[cfg_attr(not(windows), allow(unused_variables))]
    pub(super) fn detect_rename_conflict(
        old_path: &std::path::Path,
        old_name: &str,
        new_path: &std::path::Path,
        new_name: &str,
    ) -> bool {
        #[cfg(windows)]
        let same_ci_name = new_name.eq_ignore_ascii_case(old_name);
        #[cfg(not(windows))]
        let same_ci_name = new_path == old_path;

        if same_ci_name {
            return false;
        }
        let _ = old_path;
        std::fs::symlink_metadata(new_path).is_ok()
    }

    pub(super) fn format_meta_timestamp(meta: Option<&std::fs::Metadata>) -> String {
        meta.and_then(|m| m.modified().ok())
            .map(|t| crate::ui::views::helpers::format_system_time(Some(t)))
            .unwrap_or_else(|| "\u{2014}".to_string())
    }

    pub fn reopen_rename_with_text(
        &mut self,
        pane_focus: crate::core::navigation_manager::PaneFocus,
        index: usize,
        prefill: String,
        cx: &mut Context<Self>,
    ) {
        self.state.main_view.active_pane = pane_focus;
        let updated = {
            let view = self.state.pane_view_mut(pane_focus);
            if index < view.items.len() {
                view.renaming_index = Some(index);
                view.rename_input =
                    crate::ui::components::text_input::TextInputState::with_text(prefill, true);
                true
            } else {
                false
            }
        };
        if updated {
            self.state.pending_focus_main = true;
            cx.notify();
        }
    }

    /// Confirm the modal Rename dialog (`DialogType::Rename`).
    pub fn confirm_rename_dialog(&mut self, cx: &mut Context<Self>) {
        let (index, raw_name) = match self.state.active_dialog {
            Some(DialogType::Rename {
                item_index,
                ref input,
                ..
            }) => (item_index, input.text.clone()),
            _ => return,
        };
        let new_name = raw_name.trim().to_string();
        self.close_dialog(cx);
        if new_name.is_empty() {
            return;
        }
        let pane_focus = self.state.active_pane_focus();
        let old_path = match self.state.pane_view(pane_focus).items.get(index) {
            Some(it) => it.path.as_path().to_path_buf(),
            None => return,
        };
        let old_name = old_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if new_name == old_name {
            return;
        }
        let Some(parent) = old_path.parent() else {
            return;
        };
        let new_path = parent.join(&new_name);
        if Self::detect_rename_conflict(&old_path, &old_name, &new_path, &new_name) {
            let suggested_name = Self::unique_rename_candidate(parent, &new_name);
            let src_meta = std::fs::symlink_metadata(&old_path).ok();
            let dst_meta = std::fs::symlink_metadata(&new_path).ok();
            self.state.active_dialog = Some(DialogType::RenameConflict {
                pane_focus,
                item_index: index,
                old_path,
                old_name,
                new_path,
                new_name,
                suggested_name,
                source_size: src_meta.as_ref().map(|m| m.len()).unwrap_or(0),
                source_modified: Self::format_meta_timestamp(src_meta.as_ref()),
                source_is_dir: src_meta.as_ref().is_some_and(|m| m.is_dir()),
                existing_size: dst_meta.as_ref().map(|m| m.len()).unwrap_or(0),
                existing_modified: Self::format_meta_timestamp(dst_meta.as_ref()),
                existing_is_dir: dst_meta.as_ref().is_some_and(|m| m.is_dir()),
            });
            cx.notify();
            return;
        }
        self.apply_resolved_rename(pane_focus, index, old_path, new_path, new_name, false, cx);
    }

    /// Confirm the Create Archive modal dialog (`DialogType::CreateArchive`).
    pub fn confirm_create_archive(&mut self, cx: &mut Context<Self>) {
        let state = match self.state.active_dialog {
            Some(DialogType::CreateArchive { ref state }) => state.clone(),
            _ => return,
        };
        self.close_dialog(cx);
        if state.source_paths.is_empty() {
            return;
        }
        let sources: Vec<FilesPath> = state
            .source_paths
            .iter()
            .cloned()
            .map(FilesPath::from)
            .collect();
        let dest = FilesPath::from(state.destination_path());
        let name = dest
            .as_path()
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "Archive".to_string());
        let progress_engine = self.state.progress_engine.clone();
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        cx.foreground_executor()
            .spawn(async move {
                use crate::core::progress::OpKind;
                let job_id = progress_engine
                    .start_job_with_meta(
                        format!("Compressing {}", name),
                        OpKind::Compress,
                        Some(dest.clone()),
                        sources.len() as u64,
                    )
                    .await;
                let res =
                    crate::storage::archive_service::ArchiveService::create_zip(&sources, &dest)
                        .await;
                match res {
                    Ok(()) => progress_engine.complete_job(job_id).await,
                    Err(e) => progress_engine.fail_job(job_id, e.to_string()).await,
                }
                let _ = weak.update(&mut async_cx, |this, cx| {
                    this.refresh(cx);
                });
            })
            .detach();
    }

    /// Confirm the Create Shortcut modal dialog (`DialogType::CreateShortcut`).
    pub fn confirm_create_shortcut(&mut self, cx: &mut Context<Self>) {
        let state = match self.state.active_dialog {
            Some(DialogType::CreateShortcut { ref state }) => state.clone(),
            _ => return,
        };
        self.close_dialog(cx);
        if state.target_path.as_os_str().is_empty() {
            return;
        }
        let link_path = state.shortcut_path();
        let mut opts = crate::core::shortcut_service::ShortcutOptions::new(
            FilesPath::from(state.target_path),
            FilesPath::from(link_path),
        );
        opts.description = state.description;
        opts.working_directory = state.working_directory.map(FilesPath::from);
        opts.arguments = state.arguments;
        opts.icon_path = state.icon_path.map(FilesPath::from);
        opts.icon_index = state.icon_index;
        opts.run_as_admin = state.run_as_admin;
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            crate::core::shortcut_service::ShortcutService::create_shortcut(opts)
        });
        cx.foreground_executor()
            .spawn(async move {
                let _ = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    this.refresh(cx);
                });
            })
            .detach();
    }

    #[allow(clippy::too_many_arguments)]
    pub fn apply_resolved_rename(
        &mut self,
        pane_focus: crate::core::navigation_manager::PaneFocus,
        idx: usize,
        old_path: std::path::PathBuf,
        new_path: std::path::PathBuf,
        new_name: String,
        replace_existing: bool,
        cx: &mut Context<Self>,
    ) {
        if replace_existing && std::fs::symlink_metadata(&new_path).is_ok()
            && let Err(e) = trash::delete(&new_path) {
                tracing::error!("Failed to trash existing item before replace rename {:?}: {}", new_path, e);
                self.state.status_center.push_notification(
                    "Rename Failed".to_string(),
                    format!("Could not move existing \"{}\" to Recycle Bin: {}", new_name, e),
                    crate::ui::components::status_center::ToastSeverity::Error,
                    None,
                );
                cx.notify();
                return;
            }

        let action = crate::core::undo_redo::RenameAction {
            old_path: FilesPath::new(old_path.clone()),
            new_path: FilesPath::new(new_path.clone()),
        };
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            use crate::core::undo_redo::UndoableAction;
            action.execute().map(|()| action)
        });
        cx.foreground_executor()
            .spawn(async move {
                let outcome = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| match outcome {
                    Ok(executed) => {
                        this.state.undo_redo.record_executed(Box::new(executed));
                        let new_fp = FilesPath::new(new_path.clone());
                        let view = this.state.pane_view_mut(pane_focus);
                        if replace_existing {
                            let old_target = old_path.as_path();
                            view.items.retain(|it| {
                                it.path.as_path() == old_target
                                    || it.path.as_path() != new_path.as_path()
                            });
                            view.tree_top_items.retain(|it| {
                                it.path.as_path() == old_target
                                    || it.path.as_path() != new_path.as_path()
                            });
                            for children in view.tree_children_cache.values_mut() {
                                children.retain(|it| {
                                    it.path.as_path() == old_target
                                        || it.path.as_path() != new_path.as_path()
                                });
                            }
                        }
                        let target_idx = view
                            .items
                            .iter()
                            .position(|it| it.path.as_path() == old_path.as_path())
                            .unwrap_or(idx);
                        if let Some(item) = view.items.get_mut(target_idx) {
                            item.name = new_name.clone();
                            item.path = new_fp.clone();
                        }
                        for item in &mut view.tree_top_items {
                            if item.path.as_path() == old_path.as_path() {
                                item.name = new_name.clone();
                                item.path = new_fp.clone();
                            }
                        }
                        for children in view.tree_children_cache.values_mut() {
                            for item in children.iter_mut() {
                                if item.path.as_path() == old_path.as_path() {
                                    item.name = new_name.clone();
                                    item.path = new_fp.clone();
                                }
                            }
                        }
                        view.bump_items_revision();
                        let updated_items = view.items.clone();
                        this.state.pane_file_items(pane_focus).update(cx, |m, _| {
                            m.items = updated_items;
                        });
                        this.state.status_center.push_notification(
                            "Renamed".to_string(),
                            format!("Renamed to \"{}\"", new_name),
                            crate::ui::components::status_center::ToastSeverity::Success,
                            None,
                        );
                        cx.notify();
                    }
                    Err(e) => {
                        tracing::error!("Failed to rename {:?} to {:?}: {}", old_path, new_path, e);
                        this.state.status_center.push_notification(
                            "Rename Failed".to_string(),
                            format!("Could not rename to \"{}\": {}", new_name, e),
                            crate::ui::components::status_center::ToastSeverity::Error,
                            None,
                        );
                        cx.notify();
                    }
                });
            })
            .detach();
    }

    pub fn commit_rename(&mut self, cx: &mut Context<Self>) {
        let active_focus = self.state.active_pane_focus();
        let target_pane = if self.state.pane_view(active_focus).renaming_index.is_some() {
            Some(active_focus)
        } else if self.state.main_view.renaming_index.is_some() {
            Some(crate::core::navigation_manager::PaneFocus::Primary)
        } else if self.state.secondary_view.renaming_index.is_some() {
            Some(crate::core::navigation_manager::PaneFocus::Secondary)
        } else {
            None
        };

        let Some(pane_focus) = target_pane else {
            return;
        };

        let rename_info = {
            let view = self.state.pane_view_mut(pane_focus);
            if let Some(idx) = view.renaming_index {
                let new_name = view.rename_input.text.trim().to_string();
                view.clear_rename_state();
                view.items.get(idx).map(|item| (idx, item.path.clone(), item.name.clone(), new_name))
            } else {
                None
            }
        };
        if let Some((idx, old_path, old_name, new_name)) = rename_info {
            if !new_name.is_empty() && new_name != old_name {
                if new_name == "."
                    || new_name == ".."
                    || new_name
                        .chars()
                        .any(|c| ['/', '\\', ':', '*', '?', '"', '<', '>', '|'].contains(&c) || c.is_control())
                {
                    self.state.status_center.push_notification(
                        "Invalid File Name".to_string(),
                        "File names cannot contain \\ / : * ? \" < > |".to_string(),
                        crate::ui::components::status_center::ToastSeverity::Warning,
                        None,
                    );
                    cx.notify();
                    return;
                }

                if let Some(parent) = old_path.as_path().parent() {
                    let new_path = parent.join(&new_name);
                    if Self::detect_rename_conflict(
                        old_path.as_path(),
                        &old_name,
                        &new_path,
                        &new_name,
                    ) {
                        let src_meta = std::fs::symlink_metadata(old_path.as_path()).ok();
                        let dst_meta = std::fs::symlink_metadata(&new_path).ok();
                        let suggested_name = Self::unique_rename_candidate(parent, &new_name);
                        self.state.active_dialog =
                            Some(crate::ui::components::dialogs::DialogType::RenameConflict {
                                pane_focus,
                                item_index: idx,
                                old_path: old_path.as_path().to_path_buf(),
                                old_name,
                                new_path,
                                new_name,
                                suggested_name,
                                source_size: src_meta.as_ref().map(|m| m.len()).unwrap_or(0),
                                source_modified: Self::format_meta_timestamp(src_meta.as_ref()),
                                source_is_dir: src_meta.as_ref().is_some_and(|m| m.is_dir()),
                                existing_size: dst_meta.as_ref().map(|m| m.len()).unwrap_or(0),
                                existing_modified: Self::format_meta_timestamp(dst_meta.as_ref()),
                                existing_is_dir: dst_meta.as_ref().is_some_and(|m| m.is_dir()),
                            });
                        cx.notify();
                        return;
                    }

                    self.apply_resolved_rename(
                        pane_focus,
                        idx,
                        old_path.as_path().to_path_buf(),
                        new_path,
                        new_name,
                        false,
                        cx,
                    );
                    return;
                }
            }
            cx.notify();
        }
    }

    pub fn cancel_rename(&mut self, cx: &mut Context<Self>) {
        self.state.main_view.clear_rename_state();
        self.state.secondary_view.clear_rename_state();
        cx.notify();
    }

    /// Yazi-style `$EDITOR` bulk rename: writes selected filenames to a temp `.txt` file,
    /// launches `$VISUAL`/`$EDITOR` (fallback `notepad.exe` on Windows, `vi` on Unix) off-thread,
    /// parses edited lines when the editor exits, and applies validated renames.
    pub fn bulk_rename_in_editor(&mut self, cx: &mut Context<Self>) {
        let view = self.state.active_view();
        let selected: Vec<(std::path::PathBuf, String)> = view
            .selected_indices
            .iter()
            .filter_map(|&idx| view.items.get(idx))
            .map(|item| (item.path.as_path().to_path_buf(), item.name.clone()))
            .collect();

        if selected.is_empty() {
            return;
        }

        let editor = std::env::var("VISUAL")
            .or_else(|_| std::env::var("EDITOR"))
            .unwrap_or_else(|_| {
                if cfg!(windows) {
                    "notepad.exe".to_string()
                } else {
                    "vi".to_string()
                }
            });

        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            let tmp_path = std::env::temp_dir().join(format!(
                "files_rs_bulk_rename_{}_{}.txt",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis()
            ));
            let content: String = selected
                .iter()
                .map(|(_, name)| name.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            if let Err(e) = std::fs::write(&tmp_path, content) {
                return Err(format!("Failed to write temp file: {e}"));
            }

            let status = std::process::Command::new(&editor).arg(&tmp_path).status();
            let edited = std::fs::read_to_string(&tmp_path);
            let _ = std::fs::remove_file(&tmp_path);

            let status = status.map_err(|e| format!("Failed to launch editor \"{editor}\": {e}"))?;
            if !status.success() {
                return Err("Editor exited with non-zero status; rename aborted".to_string());
            }
            let edited = edited.map_err(|e| format!("Failed to read edited filenames: {e}"))?;
            let lines: Vec<String> = edited
                .lines()
                .map(|l| l.trim_end_matches('\r').to_string())
                .collect();
            if lines.len() != selected.len() {
                return Err(format!(
                    "Line count mismatch (expected {}, got {}); rename aborted",
                    selected.len(),
                    lines.len()
                ));
            }

            let mut renamed = 0usize;
            let mut errors = 0usize;
            for ((old_path, old_name), new_name) in selected.into_iter().zip(lines) {
                if new_name == old_name {
                    continue;
                }
                if new_name.is_empty()
                    || new_name == "."
                    || new_name == ".."
                    || new_name.contains('/')
                    || new_name.contains('\\')
                {
                    errors += 1;
                    continue;
                }
                let Some(parent) = old_path.parent() else {
                    errors += 1;
                    continue;
                };
                let new_path = parent.join(&new_name);
                if std::fs::rename(&old_path, &new_path).is_ok() {
                    renamed += 1;
                } else {
                    errors += 1;
                }
            }
            Ok((renamed, errors))
        });

        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| match res {
                    Ok((renamed, errors)) => {
                        this.refresh(cx);
                        this.push_toast(
                            if errors == 0 {
                                format!("Bulk renamed {renamed} item(s)")
                            } else {
                                format!("Bulk renamed {renamed} item(s), {errors} skipped/failed")
                            },
                            if errors == 0 {
                                crate::ui::components::status_center::ToastSeverity::Info
                            } else {
                                crate::ui::components::status_center::ToastSeverity::Warning
                            },
                            cx,
                        );
                    }
                    Err(e) => this.push_toast(
                        e,
                        crate::ui::components::status_center::ToastSeverity::Warning,
                        cx,
                    ),
                });
            })
            .detach();
    }

}
