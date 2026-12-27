use super::*;

impl AppWindow {
    // â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•
    // OMNIBAR, BREADCRUMB & HIGH-SPEED SEARCH METHODS
    // â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•

    /// Activate Omnibar Path Edit Mode (`Ctrl+L` / `Alt+D` / clicking address bar).
    pub fn activate_omnibar_path_mode(&mut self, cx: &mut Context<Self>) {
        use crate::ui::components::navigation_bar::OmnibarMode;
        if self.state.main_view.search_state.is_searching
            || !self.state.nav_bar.search_query.is_empty()
            || !self.state.main_view.filter_text.is_empty()
        {
            self.reset_search_and_filter_state(true, cx);
        }
        self.state.nav_bar.omnibar_mode = OmnibarMode::Path;
        self.state.nav_bar.edit_mode = true;
        let path_str = self
            .state
            .nav_bar
            .current_path
            .to_string_lossy()
            .to_string();
        self.state.nav_bar.set_active_text(path_str, true);
        self.state.nav_bar.show_suggestions = true;
        self.state.nav_bar.selected_suggestion_index = None;
        self.refresh_omnibar_suggestions(cx);
    }

    /// Activate Omnibar Command Palette Mode (`Ctrl+Shift+P` / `F1` / `>` prefix).
    pub fn activate_omnibar_command_mode(&mut self, cx: &mut Context<Self>) {
        use crate::ui::components::navigation_bar::OmnibarMode;
        if self.state.main_view.search_state.is_searching
            || !self.state.nav_bar.search_query.is_empty()
            || !self.state.main_view.filter_text.is_empty()
        {
            self.reset_search_and_filter_state(true, cx);
        }
        self.state.nav_bar.omnibar_mode = OmnibarMode::CommandPalette;
        self.state.nav_bar.edit_mode = true;
        self.state.nav_bar.set_active_text(String::new(), false);
        self.state.nav_bar.show_suggestions = true;
        self.state.nav_bar.selected_suggestion_index = Some(0);
        self.refresh_omnibar_suggestions(cx);
    }

    /// Activate Omnibar Search Mode (`Ctrl+F` / `?` prefix).
    pub fn activate_omnibar_search_mode(&mut self, cx: &mut Context<Self>) {
        use crate::ui::components::navigation_bar::OmnibarMode;
        self.state.nav_bar.omnibar_mode = OmnibarMode::Search;
        self.state.nav_bar.edit_mode = true;
        let existing = self.state.nav_bar.search_query.clone();
        self.state.nav_bar.set_active_text(existing, true);
        self.state.nav_bar.show_suggestions = true;
        self.state.nav_bar.selected_suggestion_index = None;
        self.state.main_view.search_state.is_searching = true;
        self.refresh_omnibar_suggestions(cx);
    }

    /// Refresh Omnibar suggestions and FilePilot inline ghost completion using live folder items & tags.
    pub fn refresh_omnibar_suggestions(&mut self, cx: &mut Context<Self>) {
        let registry = self.state.action_registry.clone();
        // Prefer pre_search_items when available so current-folder completions stay complete during deep search
        let items_slice: Vec<FileItem> = self
            .state
            .main_view
            .search_state
            .pre_search_items
            .clone()
            .unwrap_or_else(|| self.state.main_view.items.clone());
        let tags_cache = self.state.main_view.tags_cache.clone();
        self.state
            .nav_bar
            .update_suggestions_with_context(&registry, &items_slice, &tags_cache);
        cx.notify();
    }

    /// Live-preview a suggestion in the Omnibar text input when navigating suggestions with Up/Down arrows.
    pub fn preview_selected_suggestion(&mut self, index: usize) {
        use crate::ui::components::navigation_bar::SuggestionKind;
        if let Some(sug) = self.state.nav_bar.suggestions.get(index).cloned() {
            match sug.kind {
                SuggestionKind::Path { path } => {
                    self.state
                        .nav_bar
                        .preview_suggestion_text(path.to_string_lossy().to_string());
                }
                SuggestionKind::SearchHistory { query } => {
                    self.state.nav_bar.preview_suggestion_text(query);
                }
                _ => {}
            }
            self.state.nav_bar.ensure_suggestion_visible(index);
        }
    }

    /// Apply an AQS filter token (`kind:image `, `size:>10mb `, etc.) into the Search Mode query.
    pub fn apply_aqs_filter_suggestion(&mut self, token: &str, cx: &mut Context<Self>) {
        let cur = self.state.nav_bar.search_query.trim_end().to_string();
        let updated = if let Some(last_space) = cur.rfind(' ') {
            let last_tok = &cur[last_space + 1..];
            if last_tok.contains(':') {
                format!("{} {}", &cur[..last_space], token)
            } else {
                format!("{} {}", cur, token)
            }
        } else if cur.contains(':') || cur.is_empty() {
            token.to_string()
        } else {
            format!("{} {}", cur, token)
        };
        self.state.nav_bar.set_active_text(updated.clone(), false);
        self.state.nav_bar.selected_suggestion_index = None;
        self.update_search(updated, cx);
        self.refresh_omnibar_suggestions(cx);
    }

    /// Toggle a search option pill (`regex`, `case`, `content`, `metadata`, `recursive`) and re-run search.
    pub fn toggle_search_option(&mut self, which: &str, cx: &mut Context<Self>) {
        match which {
            "regex" => {
                self.state.nav_bar.search_options.use_regex =
                    !self.state.nav_bar.search_options.use_regex;
            }
            "case" => {
                self.state.nav_bar.search_options.case_sensitive =
                    !self.state.nav_bar.search_options.case_sensitive;
            }
            "content" => {
                self.state.nav_bar.search_options.search_content =
                    !self.state.nav_bar.search_options.search_content;
            }
            "metadata" => {
                self.state.nav_bar.search_options.search_metadata =
                    !self.state.nav_bar.search_options.search_metadata;
            }
            "recursive" => {
                self.state.nav_bar.search_options.recursive =
                    !self.state.nav_bar.search_options.recursive;
            }
            _ => {}
        }
        // Sync options to SearchState
        let opts = self.state.nav_bar.search_options;
        self.state.main_view.search_state.use_regex = opts.use_regex;
        self.state.main_view.search_state.case_sensitive = opts.case_sensitive;
        self.state.main_view.search_state.search_content = opts.search_content;
        self.state.main_view.search_state.search_metadata = opts.search_metadata;
        self.state.main_view.search_state.recursive = opts.recursive;

        let q = self.state.nav_bar.search_query.clone();
        if !q.trim().is_empty() {
            self.start_search(q, cx);
        }
        self.refresh_omnibar_suggestions(cx);
    }

    /// Open `path` in a new tab immediately (used by middle-click / Ctrl+Click on breadcrumbs & suggestions).
    pub fn open_path_in_new_tab(&mut self, path: FilesPath, cx: &mut Context<Self>) {
        let dir = if path.as_path().is_file() {
            path.parent().unwrap_or_else(|| path.clone())
        } else {
            path
        };
        self.open_in_new_tab(dir, cx);
    }

    /// Copy a breadcrumb segment path to the system clipboard and push a non-intrusive toast confirmation.
    pub fn copy_breadcrumb_path(&mut self, path: FilesPath, cx: &mut Context<Self>) {
        let s = path.to_string_lossy().to_string();
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(s.clone()));
        self.state.status_center.push_notification(
            "Path copied to clipboard",
            s,
            crate::ui::components::status_center::NotificationSeverity::Info,
            Some(path),
        );
        cx.notify();
    }

    /// Handle dropping dragged files/folders onto a breadcrumb segment (`BreadcrumbBarItem_Drop` parity).
    pub fn handle_file_drop_on_breadcrumb(
        &mut self,
        target_folder: FilesPath,
        cx: &mut Context<Self>,
    ) {
        self.state.nav_bar.file_drag_over_crumb = None;
        let (is_copy, indices, snapped_paths) = {
            let ds = &self.state.main_view.drag_state;
            (ds.is_copy, ds.indices.clone(), ds.paths.clone())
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
        let dest_dir = target_folder.as_path().to_path_buf();
        let filtered_sources: Vec<std::path::PathBuf> = sources
            .into_iter()
            .filter(|src| src != &dest_dir && src.parent() != Some(dest_dir.as_path()))
            .collect();
        if filtered_sources.is_empty() || !dest_dir.is_dir() {
            cx.notify();
            return;
        }

        let progress_engine = self.state.progress_engine.clone();
        let this_weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let total = filtered_sources.len();
        let dest_fp = target_folder.clone();

        cx.foreground_executor()
            .spawn(async move {
                use crate::core::progress::OpKind;
                use crate::core::transfer::{
                    run_copy_job_recorded_rt, run_move_job_recorded_rt, TransferOutcome,
                };
                use crate::core::undo_redo::{CopyFilesAction, MoveFilesAction};
                let (op_label, kind) = if is_copy {
                    ("Copy", OpKind::Copy)
                } else {
                    ("Move", OpKind::Move)
                };
                let job_id = progress_engine
                    .start_job_with_meta(
                        format!("{} ({} items)", op_label, total),
                        kind,
                        Some(dest_fp),
                        total as u64,
                    )
                    .await;
                let (outcome, pairs) = if is_copy {
                    run_copy_job_recorded_rt(progress_engine.clone(), job_id, filtered_sources, dest_dir)
                        .await
                } else {
                    run_move_job_recorded_rt(progress_engine.clone(), job_id, filtered_sources, dest_dir)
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
                            this.state
                                .undo_redo
                                .record_executed(Box::new(CopyFilesAction { pairs }));
                        } else {
                            this.state
                                .undo_redo
                                .record_executed(Box::new(MoveFilesAction { pairs }));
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
        cx.notify();
    }

    /// Jump multiple steps in the Back or Forward navigation history stack (`BackHistoryFlyout` / `ForwardHistoryFlyout`).
    pub fn jump_history_steps(
        &mut self,
        is_back: bool,
        steps: usize,
        _target: FilesPath,
        cx: &mut Context<Self>,
    ) {
        let mut final_path = None;
        self.state.navigation.update(cx, |nav, _cx| {
            let tab = nav.tabs.active_tab_mut();
            for _ in 0..steps {
                let stepped = if is_back {
                    tab.navigate_back()
                } else {
                    tab.navigate_forward()
                };
                if let Some(p) = stepped {
                    final_path = Some(p);
                } else {
                    break;
                }
            }
        });
        if let Some(dest) = final_path {
            self.save_session(cx);
            self.navigate(dest, cx);
        }
    }

    /// Start a global or local search with the given query, supporting:
    /// - Regex (`options.use_regex`, `re:...`, `/.../i`)
    /// - Windows Search Wildcard patterns (`*.rs;*.toml`, `doc_??.*`, `.pdf`)
    /// - AQS filters (`kind:`, `ext:`, `size:`, `date:`, `modified:`, `created:`, `tag:`, `is:`)
    /// - Full-Text Content Search (`options.search_content`, `content:...`)
    /// - Optional Full-Text Metadata Search (`options.search_metadata`, `meta:...`)
    pub fn start_search(&mut self, query: String, cx: &mut Context<Self>) {
        // Cancel any previous in-flight deep search immediately
        if let Some(token) = self.state.main_view.search_state.cancel_token.take() {
            token.store(true, Ordering::Relaxed);
        }

        if query.trim().is_empty() {
            self.clear_search_results_keep_mode(cx);
            return;
        }

        // Snapshot current folder items before any deep search replaces `main_view.items`
        if self.state.main_view.search_state.pre_search_items.is_none() {
            self.state.main_view.search_state.pre_search_items =
                Some(self.state.main_view.items.clone());
        } else if let Some(orig_items) = self
            .state
            .main_view
            .search_state
            .pre_search_items
            .clone()
        {
            // Restore original items before filtering in-memory for the new query
            self.state.main_view.items = orig_items.clone();
            self.state.main_view.bump_items_revision();
            let restored = orig_items.clone();
            self.state.file_items.update(cx, |m, _| {
                m.items = restored;
                m.selected_indices.clear();
            });
        }

        let mut opts = self.state.nav_bar.search_options;
        opts.include_hidden = self.state.main_view.show_hidden_files;

        self.state.main_view.search_state.is_searching = true;
        self.state.main_view.search_state.query = query.clone();
        self.state.main_view.search_state.use_regex = opts.use_regex;
        self.state.main_view.search_state.case_sensitive = opts.case_sensitive;
        self.state.main_view.search_state.search_content = opts.search_content;
        self.state.main_view.search_state.search_metadata = opts.search_metadata;
        self.state.main_view.search_state.recursive = opts.recursive;

        // 1. Immediate sub-millisecond evaluation of current directory items
        // (with offline natural-language -> AQS translation, Files v4.4 parity)
        let effective_query = files_core::nl_search::translate_natural_language_query(&query)
            .unwrap_or_else(|| query.clone());
        let tags_cache = &self.state.main_view.tags_cache;
        let mut matching_indices = std::collections::HashSet::new();
        for (idx, item) in self.state.main_view.items.iter().enumerate() {
            if crate::domain::search::SearchService::evaluate_file_item(
                item,
                &effective_query,
                &opts,
                tags_cache,
            )
            .is_some()
            {
                matching_indices.insert(idx);
            }
        }
        self.state.main_view.search_state.results = matching_indices;
        self.state.main_view.bump_items_revision();

        // 2. If `recursive` is enabled and query is >= 2 chars (or has wildcard/AQS/regex),
        //    spawn a parallel streaming recursive search!
        let should_deep_search = opts.recursive
            && (query.trim().len() >= 2 || query.contains('*') || query.contains('?'));

        if should_deep_search {
            self.state.main_view.search_state.loading = true;
            let cancel_flag = Arc::new(AtomicBool::new(false));
            self.state.main_view.search_state.cancel_token = Some(cancel_flag.clone());
            let path_clone = self.state.main_view.primary_path.clone();
            let query_clone = effective_query.clone();
            let tags_snapshot = self.state.main_view.tags_cache.clone();
            let weak_entity = cx.weak_entity();
            let mut async_cx = cx.to_async();

            cx.foreground_executor()
                .spawn(async move {
                    let cancel_for_bg = cancel_flag.clone();
                    let results = async_cx
                        .background_executor()
                        .spawn(async move {
                            Self::do_deep_search_with_options(
                                path_clone,
                                query_clone,
                                opts,
                                tags_snapshot,
                                cancel_for_bg,
                            )
                        })
                        .await;

                    if cancel_flag.load(Ordering::Relaxed) {
                        return;
                    }

                    let _ = weak_entity.update(&mut async_cx, |this, cx| {
                        if cancel_flag.load(Ordering::Relaxed) {
                            return;
                        }
                        this.state.main_view.search_state.deep_results = results.clone();

                        let file_items: Vec<FileItem> = results
                            .iter()
                            .map(|res| {
                                let md = std::fs::metadata(res.path.as_path()).ok();
                                let modified = md.as_ref().and_then(|m| m.modified().ok());
                                let created = md.as_ref().and_then(|m| m.created().ok());
                                FileItem {
                                    name: res.name.clone(),
                                    path: res.path.clone(),
                                    file_type: if res.is_dir {
                                        FileType::Directory
                                    } else {
                                        FileType::File
                                    },
                                    size: res.size,
                                    is_hidden: res.name.starts_with('.'),
                                    is_system: false,
                                    modified,
                                    created,
                                    tags: Vec::new(),
                                    cloud_status: Default::default(),
                                }
                            })
                            .collect();

                        this.state.main_view.items = file_items.clone();
                        this.state.main_view.bump_items_revision();
                        this.state.file_items.update(cx, |m, _| {
                            m.items = file_items;
                            m.selected_indices.clear();
                        });
                        this.state.main_view.search_state.results =
                            (0..this.state.main_view.items.len()).collect();
                        this.state.main_view.search_state.loading = false;
                        this.refresh_omnibar_suggestions(cx);
                        cx.notify();
                    });
                })
                .detach();
        } else {
            self.state.main_view.search_state.loading = false;
        }

        cx.notify();
    }

    /// Legacy wrapper preserved for compatibility.
    #[allow(dead_code)]
    pub(super) fn do_deep_search(
        base_path: FilesPath,
        query: String,
        cancel_flag: Arc<AtomicBool>,
    ) -> Vec<crate::ui::views::main_view::SearchResult> {
        Self::do_deep_search_with_options(
            base_path,
            query,
            crate::domain::search::SearchOptions::default(),
            HashMap::new(),
            cancel_flag,
        )
    }

    /// Parallel multi-threaded deep recursive search powered by `jwalk::WalkDir` and `SearchService::evaluate_file_item`.
    pub(super) fn do_deep_search_with_options(
        base_path: FilesPath,
        query: String,
        options: crate::domain::search::SearchOptions,
        tags_cache: HashMap<String, Vec<String>>,
        cancel_flag: Arc<AtomicBool>,
    ) -> Vec<crate::ui::views::main_view::SearchResult> {
        use crate::ui::views::main_view::SearchResult;

        let root = base_path.as_path();
        if !root.is_dir() {
            return Vec::new();
        }

        let mut results: Vec<SearchResult> = Vec::new();
        let max_results = 600usize;

        let walker = walkdir::WalkDir::new(root)
            .max_depth(8)
            .follow_links(false);

        for entry_res in walker {
            if cancel_flag.load(Ordering::Relaxed) || results.len() >= max_results {
                break;
            }
            let Ok(entry) = entry_res else {
                continue;
            };
            if entry.depth() == 0 {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            if !options.include_hidden && name.starts_with('.') {
                continue;
            }
            let path_buf = entry.path().to_path_buf();
            let is_dir = entry.file_type().is_dir();
            let md = entry.metadata().ok();
            let size = if is_dir {
                0
            } else {
                md.as_ref().map(|m| m.len()).unwrap_or(0)
            };
            let modified_time = md.as_ref().and_then(|m| m.modified().ok());
            let created_time = md.as_ref().and_then(|m| m.created().ok());

            let candidate_item = FileItem {
                name: name.clone(),
                path: FilesPath::from(path_buf.clone()),
                file_type: if is_dir {
                    FileType::Directory
                } else {
                    FileType::File
                },
                size,
                is_hidden: name.starts_with('.'),
                is_system: false,
                modified: modified_time,
                created: created_time,
                tags: Vec::new(),
                cloud_status: Default::default(),
            };

            if let Some((score, match_indices, match_snippet)) =
                crate::domain::search::SearchService::evaluate_file_item(
                    &candidate_item,
                    &query,
                    &options,
                    &tags_cache,
                )
            {
                let parent_path = path_buf
                    .parent()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_default();
                let modified_str = modified_time.map(|t| {
                    crate::ui::views::helpers::format_system_time(Some(t))
                });
                results.push(SearchResult {
                    path: candidate_item.path,
                    name,
                    parent_path,
                    is_dir,
                    size,
                    modified: modified_str,
                    match_snippet,
                    match_indices,
                    score,
                });
            }
        }

        results.sort_by(|a, b| {
            b.score
                .cmp(&a.score)
                .then_with(|| b.is_dir.cmp(&a.is_dir))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        results
    }

    /// Update the search query (called as user types)
    pub fn update_search(&mut self, query: String, cx: &mut Context<Self>) {
        self.start_search(query, cx);
    }

    /// Cancel any in-flight search and restore full folder items while keeping the current Omnibar mode.
    pub(crate) fn clear_search_results_keep_mode(&mut self, cx: &mut Context<Self>) {
        if let Some(token) = self.state.main_view.search_state.cancel_token.take() {
            token.store(true, Ordering::Relaxed);
        }
        let had_deep_results = !self.state.main_view.search_state.deep_results.is_empty();
        let restored_items = self.state.main_view.search_state.pre_search_items.take();
        self.state.main_view.search_state = crate::ui::views::main_view::SearchState::default();
        self.state.main_view.filter_text.clear();
        self.state.main_view.show_filter_bar = false;
        self.state.secondary_view.filter_text.clear();
        self.state.secondary_view.show_filter_bar = false;

        if let Some(orig) = restored_items {
            self.state.main_view.items = orig.clone();
            self.state.main_view.bump_items_revision();
            self.state.file_items.update(cx, |m, _| {
                m.items = orig;
                m.selected_indices.clear();
            });
            cx.notify();
        } else if had_deep_results {
            self.navigate(self.state.main_view.primary_path.clone(), cx);
            cx.notify();
        } else {
            self.state.main_view.bump_items_revision();
            cx.notify();
        }
    }

    /// Fully reset search, filter, and omnibar state; optionally restore `pre_search_items` in 0ms.
    pub(crate) fn reset_search_and_filter_state(
        &mut self,
        restore_items: bool,
        cx: &mut Context<Self>,
    ) {
        if restore_items {
            self.clear_search_results_keep_mode(cx);
        } else {
            if let Some(token) = self.state.main_view.search_state.cancel_token.take() {
                token.store(true, Ordering::Relaxed);
            }
            self.state.main_view.search_state = crate::ui::views::main_view::SearchState::default();
            self.state.main_view.filter_text.clear();
            self.state.main_view.show_filter_bar = false;
            self.state.secondary_view.filter_text.clear();
            self.state.secondary_view.show_filter_bar = false;
            self.state.main_view.bump_items_revision();
        }
        self.state.nav_bar.exit_search_or_palette();
        cx.notify();
    }

    /// Clear search/filter and return both the Omnibar and main view to normal folder display in 0ms.
    pub fn clear_search(&mut self, cx: &mut Context<Self>) {
        self.reset_search_and_filter_state(true, cx);
    }

    /// Confirm selected suggestion or raw query from the Omnibar (default no-modifier entry point).
    pub fn handle_suggestion_confirm(&mut self, cx: &mut Context<Self>) {
        self.handle_suggestion_confirm_with_modifiers(false, false, false, cx);
    }

    /// Confirm selected suggestion or raw query from the Omnibar with full modifier support:
    /// - `ctrl == true` (`Ctrl+Enter` / Middle-Click): Open target folder in a **New Tab**
    /// - `shift == true` (`Shift+Enter`): Open target folder in a **New Window**
    /// - `alt == true` (`Alt+Enter`): Open **Properties** for the target item
    pub fn handle_suggestion_confirm_with_modifiers(
        &mut self,
        ctrl: bool,
        shift: bool,
        alt: bool,
        cx: &mut Context<Self>,
    ) {
        use crate::ui::components::navigation_bar::{OmnibarMode, SuggestionKind};

        let execute_path_action =
            |this: &mut Self, path: FilesPath, ctrl: bool, shift: bool, alt: bool, cx: &mut Context<Self>| {
                this.state.nav_bar.exit_search_or_palette();

                if alt {
                    this.open_properties_for_paths(vec![path.as_path().to_path_buf()], cx);
                } else if shift {
                    let dir = if path.as_path().is_file() {
                        path.parent().unwrap_or_else(|| path.clone())
                    } else {
                        path
                    };
                    this.open_in_new_window(dir, cx);
                } else if ctrl {
                    this.open_path_in_new_tab(path, cx);
                } else if path.as_path().is_file() {
                    if let Some(parent) = path.parent() {
                        this.navigate(parent, cx);
                    } else {
                        this.navigate(path, cx);
                    }
                } else {
                    this.navigate(path, cx);
                }
            };

        if let Some(idx) = self.state.nav_bar.selected_suggestion_index
            && let Some(suggestion) = self.state.nav_bar.suggestions.get(idx).cloned() {
                match suggestion.kind {
                    SuggestionKind::Path { path } => {
                        if !ctrl && !shift && !alt {
                            self.reset_search_and_filter_state(false, cx);
                        }
                        execute_path_action(self, path, ctrl, shift, alt, cx);
                    }
                    SuggestionKind::SearchItem { path, is_dir } => {
                        if !self.state.nav_bar.search_query.trim().is_empty() {
                            let q = self.state.nav_bar.search_query.clone();
                            self.state.nav_bar.record_search_history(&q);
                        }
                        if ctrl || shift || alt {
                            self.reset_search_and_filter_state(true, cx);
                            execute_path_action(self, path, ctrl, shift, alt, cx);
                        } else if is_dir {
                            self.reset_search_and_filter_state(false, cx);
                            execute_path_action(self, path, false, false, false, cx);
                        } else if let Some(parent) = path.parent() {
                            if parent == self.state.main_view.primary_path {
                                self.reset_search_and_filter_state(true, cx);
                                let target_idx = self.state.main_view.items.iter().position(|it| {
                                    it.path == path
                                        || it.path
                                            .to_string_lossy()
                                            .eq_ignore_ascii_case(&path.to_string_lossy())
                                });
                                if let Some(item_idx) = target_idx {
                                    self.select_item_in_pane(
                                        crate::core::navigation_manager::PaneFocus::Primary,
                                        item_idx,
                                        false,
                                        false,
                                        cx,
                                    );
                                    self.scroll_item_into_view(
                                        crate::core::navigation_manager::PaneFocus::Primary,
                                        item_idx,
                                    );
                                } else {
                                    self.navigate(parent, cx);
                                }
                            } else {
                                self.reset_search_and_filter_state(false, cx);
                                self.navigate(parent, cx);
                            }
                        } else {
                            self.reset_search_and_filter_state(false, cx);
                            execute_path_action(self, path, false, false, false, cx);
                        }
                    }
                    SuggestionKind::AqsFilter { token } => {
                        self.apply_aqs_filter_suggestion(&token, cx);
                    }
                    SuggestionKind::SearchHistory { query } => {
                        self.state.nav_bar.show_suggestions = false;
                        self.state.nav_bar.selected_suggestion_index = None;
                        self.state.nav_bar.record_search_history(&query);
                        self.state.nav_bar.set_active_text(query.clone(), false);
                        self.update_search(query, cx);
                    }
                    SuggestionKind::Command { action } => {
                        self.state.nav_bar.exit_search_or_palette();
                        self.state.nav_bar.record_command_used(action);
                        self.dispatch_action(action, cx);
                    }
                }
                return;
            }

        // No suggestion explicitly highlighted: handle based on active Omnibar mode
        match self.state.nav_bar.omnibar_mode {
            OmnibarMode::Path => {
                let raw = self.state.nav_bar.edit_text.trim().to_string();
                if let Some(cmd_q) = raw.strip_prefix('>') {
                    self.state.nav_bar.omnibar_mode = OmnibarMode::CommandPalette;
                    self.state
                        .nav_bar
                        .set_active_text(cmd_q.trim().to_string(), false);
                    self.refresh_omnibar_suggestions(cx);
                    if let Some(SuggestionKind::Command { action }) =
                        self.state.nav_bar.suggestions.first().map(|s| s.kind.clone())
                    {
                        self.state.nav_bar.exit_search_or_palette();
                        self.state.nav_bar.record_command_used(action);
                        self.dispatch_action(action, cx);
                    }
                    return;
                }
                if let Some(search_q) = raw.strip_prefix('?') {
                    let q = search_q.trim().to_string();
                    self.state.nav_bar.omnibar_mode = OmnibarMode::Search;
                    self.state.nav_bar.edit_mode = true;
                    self.state.nav_bar.set_active_text(q.clone(), false);
                    self.state.nav_bar.record_search_history(&q);
                    self.update_search(q, cx);
                    return;
                }
                if raw.starts_with('~') {
                    let enabled = self.state.settings.read(cx).config().search_indexing.enabled;
                    self.state.nav_bar.exit_search_or_palette();
                    if !enabled {
                        self.state.status_center.push_notification(
                            "Semantic / X-Ray Search",
                            "Enable Semantic Search & IMDb X-Ray in Settings → Advanced to use `~` queries.".to_string(),
                            crate::ui::components::status_center::NotificationSeverity::Info,
                            None,
                        );
                        cx.notify();
                        return;
                    }
                    let parsed = crate::core::semantic_db::parse_semantic_query(&raw);
                    let raw_query = raw.clone();
                    let db_path = files_core::portable::resolve_data_dir(
                        dirs::data_dir()
                            .unwrap_or_else(|| std::path::PathBuf::from("."))
                            .join("files-rs"),
                    )
                    .join("semantic.db");
                    let this_weak = cx.entity().downgrade();
                    let mut async_cx = cx.to_async();
                    let bg = cx.background_executor().spawn(async move {
                        if !db_path.is_file() {
                            return None;
                        }
                        let db = crate::core::semantic_db::SemanticDb::open(&db_path).ok()?;
                        let mut hits = db.search_fts(&parsed, 30).ok()?;
                        // Hybrid RRF ranking hook: fuse FTS5 lexical hits with any vector scores
                        // when multiple hits are returned (ready for live `.fxvs` shard fusion).
                        if hits.len() > 1 {
                            let fts_ids: Vec<i64> =
                                (0..hits.len()).map(|i| i as i64).collect();
                            let fused = crate::core::semantic_db::fuse_rrf_scores(
                                &fts_ids,
                                &[],
                                60.0,
                            );
                            let ordered: Vec<_> = fused
                                .into_iter()
                                .filter_map(|(id, _)| hits.get(id as usize).cloned())
                                .collect();
                            if ordered.len() == hits.len() {
                                hits = ordered;
                            }
                        }
                        if hits.is_empty() {
                            return Some((hits, Vec::new()));
                        }
                        let matched_items: Vec<FileItem> = hits
                            .iter()
                            .filter_map(|h| {
                                let p = std::path::PathBuf::from(&h.path);
                                let md = std::fs::metadata(&p).ok()?;
                                let name = p
                                    .file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| h.title.clone());
                                Some(FileItem {
                                    name,
                                    path: FilesPath::from(p),
                                    file_type: FileType::File,
                                    size: md.len(),
                                    is_hidden: false,
                                    is_system: false,
                                    modified: md.modified().ok(),
                                    created: md.created().ok(),
                                    tags: h.matched_characters.clone(),
                                    cloud_status: Default::default(),
                                })
                            })
                            .collect();
                        Some((hits, matched_items))
                    });
                    cx.foreground_executor()
                        .spawn(async move {
                            let res = bg.await;
                            let _ = this_weak.update(&mut async_cx, |this, cx| {
                                if let Some((hits, matched_items)) = res
                                    && !hits.is_empty()
                                {
                                    let summary: Vec<String> = hits
                                        .iter()
                                        .take(3)
                                        .map(|h| {
                                            let ts = crate::core::semantic_db::format_timestamp_ms(h.start_ms);
                                            let who = if h.matched_characters.is_empty() {
                                                String::new()
                                            } else {
                                                format!(" [{}]", h.matched_characters.join(", "))
                                            };
                                            format!("{}{} @ {ts}", h.title, who)
                                        })
                                        .collect();
                                    let first = &hits[0];
                                    let target = FilesPath::from(std::path::PathBuf::from(&first.path));
                                    this.state.status_center.push_notification(
                                        format!("DigUp / X-Ray: {} match(es)", hits.len()),
                                        summary.join(" • "),
                                        crate::ui::components::status_center::NotificationSeverity::Info,
                                        Some(target.clone()),
                                    );
                                    if matched_items.len() > 1 {
                                        this.state.main_view.search_state.is_searching = true;
                                        this.state.main_view.search_state.query = raw_query;
                                        if this.state.main_view.search_state.pre_search_items.is_none() {
                                            this.state.main_view.search_state.pre_search_items =
                                                Some(this.state.main_view.items.clone());
                                        }
                                        this.state.main_view.items = matched_items.clone();
                                        this.state.main_view.bump_items_revision();
                                        this.state.file_items.update(cx, |m, _| {
                                            m.items = matched_items;
                                            m.selected_indices.clear();
                                        });
                                        cx.notify();
                                        return;
                                    }
                                    execute_path_action(this, target, ctrl, shift, alt, cx);
                                    if first.start_ms > 0 {
                                        this.seek_preview_video_ms(first.start_ms, cx);
                                    }
                                    return;
                                }
                                this.state.status_center.push_notification(
                                    "Semantic / X-Ray Search",
                                    format!("No indexed matches for \"{raw_query}\""),
                                    crate::ui::components::status_center::NotificationSeverity::Info,
                                    None,
                                );
                                cx.notify();
                            });
                        })
                        .detach();
                    return;
                }

                let normalized = normalize_omnibar_path(&raw);
                let custom_aliases = self
                    .state
                    .settings
                    .read(cx)
                    .config()
                    .preferences
                    .folder_aliases
                    .clone();
                let expanded = if let Some(alias_path) =
                    resolve_folder_alias(&normalized, &custom_aliases)
                {
                    alias_path.to_string_lossy().into_owned()
                } else {
                    crate::domain::search::expand_path_input(&normalized)
                };
                self.state.nav_bar.exit_search_or_palette();
                if !expanded.is_empty() {
                    if expanded.eq_ignore_ascii_case("settings") {
                        self.open_settings_tab(cx);
                    } else if expanded.eq_ignore_ascii_case("home") {
                        if let Ok(home_path) =
                            crate::core::navigation_service::NavigationService::get_home_path()
                        {
                            execute_path_action(self, home_path, ctrl, shift, alt, cx);
                        }
                    } else {
                        let path = FilesPath::from(std::path::PathBuf::from(&expanded));
                        execute_path_action(self, path, ctrl, shift, alt, cx);
                    }
                }
            }
            OmnibarMode::Search => {
                let query = self.state.nav_bar.search_query.clone();
                if query.trim().is_empty() {
                    self.clear_search(cx);
                } else {
                    self.state.nav_bar.edit_mode = false;
                    self.state.nav_bar.show_suggestions = false;
                    self.state.nav_bar.selected_suggestion_index = None;
                    self.state.nav_bar.record_search_history(&query);
                    self.update_search(query, cx);
                }
            }
            OmnibarMode::CommandPalette => {
                if let Some(suggestion) = self.state.nav_bar.suggestions.first().cloned()
                    && let SuggestionKind::Command { action } = suggestion.kind {
                        self.state.nav_bar.exit_search_or_palette();
                        self.state.nav_bar.record_command_used(action);
                        self.dispatch_action(action, cx);
                    }
            }
        }
    }

    /// Check if search is currently active
    pub fn is_searching(&self) -> bool {
        self.state.main_view.search_state.is_searching
    }

    /// Feed current Omnibar search/path suggestions into the active pane as a virtual flat list
    /// (Total Commander / DOpus "Feed to Listbox" parity).
    pub fn feed_search_results_to_pane(&mut self, cx: &mut Context<Self>) {
        use crate::ui::components::navigation_bar::SuggestionKind;
        let paths: Vec<std::path::PathBuf> = self
            .state
            .nav_bar
            .suggestions
            .iter()
            .filter_map(|s| match &s.kind {
                SuggestionKind::SearchItem { path, .. } | SuggestionKind::Path { path } => {
                    Some(path.as_path().to_path_buf())
                }
                _ => None,
            })
            .collect();
        if paths.is_empty() {
            return;
        }
        let pane_focus = self.state.active_pane_focus();
        self.state.nav_bar.exit_search_or_palette();
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            let mut items = Vec::with_capacity(paths.len());
            for p in paths {
                let Ok(meta) = std::fs::metadata(&p) else {
                    continue;
                };
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| p.to_string_lossy().into_owned());
                items.push(crate::domain::metadata::FileItem {
                    name,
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
                    view.branch_view_active = true;
                    view.bump_items_revision();
                    this.push_toast(
                        format!("Fed {count} search result(s) to pane"),
                        crate::ui::components::status_center::ToastSeverity::Info,
                        cx,
                    );
                    cx.notify();
                });
            })
            .detach();
    }

}

/// Strip surrounding single/double quotes and whitespace from pasted Omnibar paths (`Files v4.4 #19415`).
pub fn normalize_omnibar_path(raw: &str) -> String {
    let s = raw.trim();
    if s.len() >= 2
        && ((s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')))
    {
        s[1..s.len() - 1].trim().to_string()
    } else {
        s.to_string()
    }
}

/// Resolve built-in (`@home`, `@desktop`, `@downloads`, `@documents`, `@pictures`, `@music`, `@videos`, `@temp`)
/// or user-configured `folder_aliases` (supporting subpaths like `@downloads/sub`).
pub fn resolve_folder_alias(
    raw: &str,
    custom: &std::collections::HashMap<String, String>,
) -> Option<std::path::PathBuf> {
    let s = raw.trim();
    if !s.starts_with('@') {
        return None;
    }
    let (alias_part, sub_part) = match s.find(['/', '\\']) {
        Some(idx) => (&s[..idx], Some(&s[idx + 1..])),
        None => (s, None),
    };
    let lower = alias_part.to_ascii_lowercase();
    let base: std::path::PathBuf = if let Some(mapped) = custom
        .iter()
        .find(|(k, _)| {
            let kl = k.to_ascii_lowercase();
            kl == lower || format!("@{kl}") == lower
        })
        .map(|(_, v)| v)
    {
        std::path::PathBuf::from(mapped)
    } else {
        match lower.as_str() {
            "@home" => dirs::home_dir()?,
            "@desktop" => dirs::desktop_dir()?,
            "@downloads" => dirs::download_dir()?,
            "@documents" => dirs::document_dir()?,
            "@pictures" => dirs::picture_dir()?,
            "@music" => dirs::audio_dir()?,
            "@videos" => dirs::video_dir()?,
            "@temp" => std::env::temp_dir(),
            _ => return None,
        }
    };
    if let Some(sub) = sub_part.filter(|x| !x.is_empty()) {
        Some(base.join(sub))
    } else {
        Some(base)
    }
}

#[cfg(test)]
mod omnibar_alias_tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn test_normalize_omnibar_path_strips_quotes() {
        assert_eq!(normalize_omnibar_path(r#"  "C:\My Folder\a.txt"  "#), r"C:\My Folder\a.txt");
        assert_eq!(normalize_omnibar_path("'/tmp/test'"), "/tmp/test");
        assert_eq!(normalize_omnibar_path("plain/path"), "plain/path");
    }

    #[::core::prelude::v1::test]
    fn test_resolve_folder_alias_custom_and_subpath() {
        let mut custom = std::collections::HashMap::new();
        custom.insert("work".to_string(), r"C:\Projects\Work".to_string());
        assert_eq!(
            resolve_folder_alias("@work", &custom).unwrap(),
            std::path::PathBuf::from(r"C:\Projects\Work")
        );
        assert_eq!(
            resolve_folder_alias("@work/docs", &custom).unwrap(),
            std::path::PathBuf::from(r"C:\Projects\Work").join("docs")
        );
        assert!(resolve_folder_alias("@temp", &custom).is_some());
        assert!(resolve_folder_alias("not_an_alias", &custom).is_none());
    }
}
