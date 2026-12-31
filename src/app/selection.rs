use super::*;

impl AppWindow {
    /// Sort the file list by the given column (toggles direction if same column).
    pub fn sort_by(&mut self, col: SortBy, cx: &mut Context<Self>) {
        self.set_sort_column(col, cx);
    }

    /// Select a single item by its index in the currently active pane.
    pub fn select_item(&mut self, index: usize, shift: bool, ctrl: bool, cx: &mut Context<Self>) {
        let pane_focus = self.state.active_pane_focus();
        self.select_item_in_pane(pane_focus, index, shift, ctrl, cx);
    }

    /// Select an item in the specified pane (`PaneFocus::Primary` or `PaneFocus::Secondary`),
    /// supporting `Shift` range selection in visual sorted order (`visible_items_rc`) and `Ctrl` toggle.
    pub fn select_item_in_pane(
        &mut self,
        pane_focus: crate::core::navigation_manager::PaneFocus,
        index: usize,
        shift: bool,
        ctrl: bool,
        cx: &mut Context<Self>,
    ) {
        self.focus_pane(pane_focus, cx);

        {
            let view = self.state.pane_view_mut(pane_focus);
            if index >= view.items.len() {
                return;
            }
            if ctrl {
                if view.selected_indices.contains(&index) {
                    view.selected_indices.remove(&index);
                } else {
                    view.selected_indices.insert(index);
                }
                view.selection_anchor_index = Some(index);
            } else if shift {
                let visual = view.visual_order_items();
                let anchor = view
                    .selection_anchor_index
                    .or(view.last_clicked_index)
                    .or_else(|| view.selected_indices.iter().next().copied())
                    .unwrap_or(index)
                    .min(view.items.len().saturating_sub(1));
                view.selection_anchor_index = Some(anchor);
                view.selected_indices.clear();

                let pos_a = visual.iter().position(|&i| i == anchor);
                let pos_b = visual.iter().position(|&i| i == index);
                if let (Some(pa), Some(pb)) = (pos_a, pos_b) {
                    let start = pa.min(pb);
                    let end = pa.max(pb);
                    for &vi in &visual[start..=end] {
                        view.selected_indices.insert(vi);
                    }
                } else {
                    let start = anchor.min(index);
                    let end = anchor.max(index);
                    for i in start..=end {
                        view.selected_indices.insert(i);
                    }
                }
            } else {
                view.selected_indices.clear();
                view.selected_indices.insert(index);
                view.selection_anchor_index = Some(index);
            }
            view.last_clicked_index = Some(index);
        }

        // Trigger preview load if single item selected
        let single_item_info = {
            let view = self.state.pane_view(pane_focus);
            if view.selected_indices.len() == 1 {
                let idx = *view.selected_indices.iter().next().unwrap();
                view.items.get(idx).map(|item| {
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

        if let Some((item_path, is_file)) = single_item_info {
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
        }

        self.sync_pane_selection_model(pane_focus, cx);
        if self.state.picker.is_some() {
            self.sync_picker_name_from_selection();
        }
        cx.notify();
    }

    /// Scroll the active pane's `uniform_list` and `bouncy_scroll` so `item_index` is visible.
    pub fn scroll_item_into_view(
        &mut self,
        pane_focus: crate::core::navigation_manager::PaneFocus,
        item_index: usize,
    ) {
        let win_w = f32::from(self.state.last_window_size.width).max(800.0);
        let win_h = f32::from(self.state.last_window_size.height).max(600.0);
        let sidebar_w = if self.state.sidebar_visible {
            self.state.sidebar.width
        } else {
            0.0
        };
        let mut pane_w = (win_w - sidebar_w).max(240.0);
        if self.state.main_view.pane_type == crate::ui::views::main_view::PaneType::Dual {
            let ratio = self.state.main_view.dual_pane_ratio.clamp(0.2, 0.8);
            pane_w = if pane_focus == crate::core::navigation_manager::PaneFocus::Primary {
                pane_w * ratio
            } else {
                pane_w * (1.0 - ratio)
            };
        }
        let viewport_h = (win_h - 170.0).max(160.0);

        let view = self.state.pane_view_mut(pane_focus);
        if item_index >= view.items.len() {
            return;
        }

        let (item_top, item_bottom, row_h) = if view.group_by
            != crate::config::config::GroupColumn::None
            && !matches!(view.view_mode, ViewMode::Columns)
        {
            let grouped_bounds = view.grouped_item_bounds_for_view(pane_w);
            if let Some((_, (_x0, y0, _x1, y1))) =
                grouped_bounds.into_iter().find(|(idx, _)| *idx == item_index)
            {
                let rh = (y1 - y0).max(24.0);
                (y0, y1, rh)
            } else {
                return;
            }
        } else {
            let visible = view.visible_items_rc();
            let vis_pos = visible
                .iter()
                .position(|&i| i == item_index)
                .unwrap_or(item_index);
            let (row_idx, rh) = match view.view_mode {
                ViewMode::Grid => {
                    let cols = MainViewState::grid_columns_for_width(pane_w, view.zoom_level);
                    let params = MainViewState::grid_layout_params_for_width_pub(
                        pane_w,
                        view.zoom_level,
                        cols,
                    );
                    (vis_pos / params.items_per_row.max(1), params.row_height)
                }
                ViewMode::Cards => {
                    let (cols, _card_w, rh, _gap, _pad) = MainViewState::cards_layout_metrics(
                        pane_w,
                        view.zoom_level,
                        view.compact_mode,
                    );
                    (vis_pos / cols.max(1), rh)
                }
                ViewMode::List => {
                    let spec = MainViewState::list_layout_spec(
                        pane_w,
                        view.zoom_level,
                        view.compact_mode,
                    );
                    let total_rows = MainViewState::list_rows_per_col(
                        visible.len(),
                        spec.cols,
                        spec.row_height,
                        view.effective_list_viewport_h(),
                    )
                    .max(1);
                    (vis_pos % total_rows, spec.row_height)
                }
                ViewMode::Columns => {
                    let rh = MainViewState::columns_layout_spec(view.zoom_level, view.compact_mode)
                        .row_height;
                    (vis_pos, rh)
                }
                ViewMode::Details | ViewMode::Tree => {
                    let rh = MainViewState::details_layout_spec(view.zoom_level, view.compact_mode)
                        .row_height;
                    (vis_pos, rh)
                }
            };
            let top = row_idx as f32 * rh;
            (top, top + rh, rh)
        };
        let cur_scroll = (-view.bouncy_scroll.offset).max(0.0);

        let new_scroll = if item_top < cur_scroll {
            Some(item_top)
        } else if item_bottom > cur_scroll + viewport_h - row_h {
            Some((item_bottom - viewport_h + row_h).max(0.0))
        } else {
            None
        };

        if let Some(target_scroll) = new_scroll {
            view.bouncy_scroll.set_immediate_offset(-target_scroll);
            view.uniform_list_scroll_handle
                .0
                .borrow()
                .base_handle
                .set_offset(gpui::point(px(0.0), px(-target_scroll)));
        }
    }

    /// Compute and display accurate total size for all selected items (files + folders)
    /// in the status bar. Uses non-blocking `folder_size::peek_cached_size` on the UI thread
    /// (zero syscalls) and computes any uncached selected folders on the background executor.
    pub(super) fn refresh_folder_size_status(
        &mut self,
        pane_focus: crate::core::navigation_manager::PaneFocus,
        cx: &mut Context<Self>,
    ) {
        self.state.status_bar.folder_size_request_id =
            self.state.status_bar.folder_size_request_id.wrapping_add(1);
        let req_id = self.state.status_bar.folder_size_request_id;

        let (file_bytes, cached_folder_bytes, uncached_folders, single_folder_opt) = {
            let view = self.state.pane_view_mut(pane_focus);
            let mut file_sum = 0u64;
            let mut folder_sum = 0u64;
            let mut uncached = Vec::new();
            let mut single_folder = None;
            let is_single = view.selected_indices.len() == 1;

            let selected_vec: Vec<usize> = view.selected_indices.iter().copied().collect();
            for idx in selected_vec {
                if let Some(item) = view.items.get_mut(idx) {
                    if matches!(item.file_type, crate::storage::storage::FileType::Directory) {
                        if is_single {
                            single_folder = Some(item.path.clone());
                        }
                        if let Some(sz) =
                            crate::storage::folder_size::peek_cached_size(item.path.as_path())
                        {
                            item.size = sz;
                            folder_sum = folder_sum.saturating_add(sz);
                        } else if item.size > 0 {
                            folder_sum = folder_sum.saturating_add(item.size);
                        } else {
                            uncached.push(item.path.clone());
                        }
                    } else {
                        file_sum = file_sum.saturating_add(item.size);
                    }
                }
            }
            (file_sum, folder_sum, uncached, single_folder)
        };

        let immediate_total = file_bytes.saturating_add(cached_folder_bytes);
        self.state.status_bar.selected_size_bytes = immediate_total;
        if single_folder_opt.is_some() && uncached_folders.is_empty() {
            self.state.main_view.details_cache.folder_total_size = cached_folder_bytes;
        }

        if uncached_folders.is_empty() {
            self.state.status_bar.folder_size_pending = false;
            self.state.status_bar.folder_size_for = single_folder_opt;
            return;
        }

        let was_already_pending = self.state.status_bar.folder_size_pending;
        let sentinel_path = single_folder_opt
            .clone()
            .unwrap_or_else(|| uncached_folders[0].clone());
        self.state.status_bar.folder_size_pending = true;
        self.state.status_bar.folder_size_for = Some(sentinel_path.clone());
        if !was_already_pending {
            self.state.status_bar.spinner_frame = 0;
        }

        let mut trigger = cx.to_async();
        let weak = cx.weak_entity();
        let folders_to_calc = uncached_folders;
        let bg = cx.background_executor().spawn(async move {
            let mut computed: Vec<(crate::core::path_util::FilesPath, u64)> =
                Vec::with_capacity(folders_to_calc.len());
            for fp in folders_to_calc {
                let sz = crate::storage::folder_size::compute_and_store(fp.as_path());
                computed.push((fp, sz));
            }
            computed
        });
        cx.foreground_executor()
            .spawn(async move {
                let computed = bg.await;
                weak.update(&mut trigger, move |this, cx| {
                    {
                        let view = this.state.pane_view_mut(pane_focus);
                        for (fp, sz) in &computed {
                            if let Some(it) = view.items.iter_mut().find(|i| &i.path == fp) {
                                it.size = *sz;
                            }
                        }
                        view.bump_items_revision();
                    }
                    if this.state.active_pane_focus() == pane_focus
                        && this.state.status_bar.folder_size_request_id == req_id
                    {
                        let (total, single) = {
                            let view = this.state.pane_view(pane_focus);
                            let mut total = 0u64;
                            for &idx in &view.selected_indices {
                                if let Some(it) = view.items.get(idx) {
                                    if matches!(
                                        it.file_type,
                                        crate::storage::storage::FileType::Directory
                                    ) {
                                        let sz = crate::storage::folder_size::peek_cached_size(
                                            it.path.as_path(),
                                        )
                                        .unwrap_or(it.size);
                                        total = total.saturating_add(sz);
                                    } else {
                                        total = total.saturating_add(it.size);
                                    }
                                }
                            }
                            (total, view.selected_indices.len() == 1)
                        };
                        this.state.status_bar.selected_size_bytes = total;
                        this.state.status_bar.folder_size_pending = false;
                        if single {
                            this.state.main_view.details_cache.folder_total_size = total;
                        }
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();

        // Only spawn a single spinner ticker while folder_size_pending is true.
        if !was_already_pending {
            cx.spawn(
                async move |weak: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                    loop {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(220))
                            .await;
                        let cont = weak
                            .update(cx, |this, cx| {
                                if !this.state.status_bar.folder_size_pending {
                                    return false;
                                }
                                this.state.status_bar.spinner_frame =
                                    (this.state.status_bar.spinner_frame + 1) % 4;
                                cx.notify();
                                true
                            })
                            .unwrap_or(false);
                        if !cont {
                            break;
                        }
                    }
                },
            )
            .detach();
        }
    }

    /// Synchronize status bar selection counters and the GPUI `FileItems` entity for `pane_focus`.
    pub(crate) fn sync_pane_selection_model(
        &mut self,
        pane_focus: crate::core::navigation_manager::PaneFocus,
        cx: &mut Context<Self>,
    ) {
        let (items_len, sel_clone) = {
            let view = self.state.pane_view(pane_focus);
            (view.items.len(), view.selected_indices.clone())
        };
        if self.state.active_pane_focus() == pane_focus {
            self.state.status_bar.selected_count = sel_clone.len();
            self.refresh_folder_size_status(pane_focus, cx);
        }
        let need_items_sync =
            self.state.pane_file_items(pane_focus).read(cx).items.len() != items_len;
        let items_opt = if need_items_sync {
            Some(self.state.pane_view(pane_focus).items.clone())
        } else {
            None
        };
        self.state.pane_file_items(pane_focus).update(cx, |m, _| {
            if let Some(items) = items_opt {
                m.items = items;
            }
            m.selected_indices = sel_clone;
        });
    }

    /// Zero-syscall, zero-task-spawn selection model update used during live rubber-band (lasso)
    /// mouse-move frames. Sums file sizes and cached folder sizes in O(1) memory without launching
    /// background directory walks mid-drag; `end_lasso_in_pane` triggers the full background walk
    /// once for any uncached folders when the drag finishes.
    pub(super) fn sync_pane_selection_model_during_lasso(
        &mut self,
        pane_focus: crate::core::navigation_manager::PaneFocus,
        cx: &mut Context<Self>,
    ) {
        let (sel_clone, immediate_total) = {
            let view = self.state.pane_view_mut(pane_focus);
            let mut sum = 0u64;
            let sel = view.selected_indices.clone();
            for &idx in &sel {
                if let Some(item) = view.items.get_mut(idx) {
                    if matches!(item.file_type, crate::storage::storage::FileType::Directory) {
                        if let Some(sz) =
                            crate::storage::folder_size::peek_cached_size(item.path.as_path())
                        {
                            item.size = sz;
                            sum = sum.saturating_add(sz);
                        } else {
                            sum = sum.saturating_add(item.size);
                        }
                    } else {
                        sum = sum.saturating_add(item.size);
                    }
                }
            }
            (sel, sum)
        };
        if self.state.active_pane_focus() == pane_focus {
            self.state.status_bar.selected_count = sel_clone.len();
            self.state.status_bar.selected_size_bytes = immediate_total;
        }
        self.state.pane_file_items(pane_focus).update(cx, |m, _| {
            m.selected_indices = sel_clone;
        });
    }

    /// Start live rubber-band (marquee) drag selection on empty background space in `pane_focus`.
    pub fn start_lasso_in_pane(
        &mut self,
        pane_focus: crate::core::navigation_manager::PaneFocus,
        pos: Point<f32>,
        list_origin: Point<f32>,
        additive: bool,
        cx: &mut Context<Self>,
    ) {
        self.focus_pane(pane_focus, cx);
        if self.state.pane_view(pane_focus).renaming_index.is_some() {
            self.commit_rename(cx);
        }
        let double_click_back = self
            .state
            .pane_view_mut(pane_focus)
            .check_empty_space_double_click();
        if double_click_back {
            let dbl_action = self
                .state
                .settings
                .read(cx)
                .config()
                .actions
                .double_click_empty_action
                .clone();
            match dbl_action.as_str() {
                "navigate_up" => {
                    self.navigate_up(cx);
                    return;
                }
                "new_folder" => {
                    self.new_folder(cx);
                    return;
                }
                "refresh" => {
                    self.refresh(cx);
                    return;
                }
                _ => {}
            }
        }
        self.state
            .pane_view_mut(pane_focus)
            .lasso_start_at_window_pos(pos, list_origin, additive);
        self.sync_pane_selection_model_during_lasso(pane_focus, cx);
        cx.notify();
    }

    /// Handle middle-click on a folder honoring `config.actions.middle_click_folder_action`.
    pub fn handle_item_middle_click(
        &mut self,
        path: FilesPath,
        is_dir: bool,
        cx: &mut Context<Self>,
    ) {
        if !is_dir {
            return;
        }
        let action = self
            .state
            .settings
            .read(cx)
            .config()
            .actions
            .middle_click_folder_action
            .clone();
        match action.as_str() {
            "new_tab" => self.open_in_new_tab(path, cx),
            "new_pane" => self.open_in_secondary_pane(path, cx),
            "new_window" => self.open_in_new_window(path, cx),
            _ => {}
        }
    }

    /// Update live rubber-band (marquee) selection rectangle as the mouse moves.
    pub fn update_lasso_in_pane(
        &mut self,
        pane_focus: crate::core::navigation_manager::PaneFocus,
        pos: Point<f32>,
        pane_w: f32,
        cx: &mut Context<Self>,
    ) {
        if !self.state.pane_view(pane_focus).is_lasso_active() {
            return;
        }
        let selection_changed = self
            .state
            .pane_view_mut(pane_focus)
            .lasso_update_at_window_pos(pos, pane_w);
        if selection_changed {
            self.sync_pane_selection_model_during_lasso(pane_focus, cx);
        }
        cx.notify();
    }

    /// Finish live rubber-band (marquee) selection when the mouse button is released.
    pub fn end_lasso_in_pane(
        &mut self,
        pane_focus: crate::core::navigation_manager::PaneFocus,
        cx: &mut Context<Self>,
    ) {
        if self.state.pane_view(pane_focus).is_lasso_active() {
            self.state.pane_view_mut(pane_focus).finish_live_lasso();
            self.sync_pane_selection_model(pane_focus, cx);
            cx.notify();
        }
    }

    /// Select all visible items in the active pane.
    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        let pane_focus = self.state.active_pane_focus();
        {
            let view = self.state.pane_view_mut(pane_focus);
            let visible = view.visual_order_items();
            view.selected_indices.clear();
            for i in visible {
                view.selected_indices.insert(i);
            }
        }
        self.sync_pane_selection_model(pane_focus, cx);
        if self.state.picker.is_some() {
            self.sync_picker_name_from_selection();
        }
        cx.notify();
    }

    /// Clear all selections in the active pane.
    pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
        let pane_focus = self.state.active_pane_focus();
        if self.state.pane_view(pane_focus).renaming_index.is_some() {
            self.commit_rename(cx);
        }
        {
            let view = self.state.pane_view_mut(pane_focus);
            view.selected_indices.clear();
            view.selection_anchor_index = None;
        }
        self.state.main_view.preview_text = None;
        self.sync_pane_selection_model(pane_focus, cx);
        if self.state.picker.is_some() {
            self.sync_picker_name_from_selection();
        }
        cx.notify();
    }

    /// Invert selection among visible items in the active pane.
    pub fn invert_selection(&mut self, cx: &mut Context<Self>) {
        let pane_focus = self.state.active_pane_focus();
        {
            let view = self.state.pane_view_mut(pane_focus);
            let visible = view.visual_order_items();
            let prev = view.selected_indices.clone();
            view.selected_indices.clear();
            for i in visible {
                if !prev.contains(&i) {
                    view.selected_indices.insert(i);
                }
            }
        }
        self.sync_pane_selection_model(pane_focus, cx);
        if self.state.picker.is_some() {
            self.sync_picker_name_from_selection();
        }
        cx.notify();
    }

    // ─────────────────────────────────────────────────────────────────────────
    // Column resize handling (Details view column header drag-to-resize)
    // ─────────────────────────────────────────────────────────────────────────

    /// Start a column resize operation. Called from resize handle on_mouse_down.
    pub fn start_column_resize(&mut self, column: String, start_x: f32, _cx: &mut Context<Self>) {
        let pane_focus = self.state.active_pane_focus();
        let widths = self.state.pane_view(pane_focus).column_widths;
        let initial_width = match column.as_str() {
            "name" => widths.name,
            "date" => widths.date,
            "type" => widths.type_col,
            "size" => widths.size,
            "miller_col1" => widths.miller_col1,
            "miller_col2" => widths.miller_col2,
            "miller_col3" => widths.miller_col3,
            _ => return,
        };
        self.column_resize = Some(ColumnResizeState {
            column,
            start_x,
            initial_width,
            original_widths: widths,
        });
    }

    /// Update column width during a resize drag. Called from on_mouse_move.
    pub fn update_column_resize(&mut self, current_x: f32) {
        if let Some(ref resize) = self.column_resize.clone() {
            let pane_focus = self.state.active_pane_focus();
            let zoom = self.state.pane_view(pane_focus).zoom_level.clamp(0.0, 1.0);
            let zoom_scale = 0.80 + zoom * 0.55;
            let delta = current_x - resize.start_x;
            let is_miller = resize.column.starts_with("miller_");
            let scaled_delta = if is_miller { delta / zoom_scale } else { delta };
            let min_w = if is_miller { 120.0 } else { 40.0 };
            let new_width = (resize.initial_width + scaled_delta).max(min_w);

            for is_sec in [false, true] {
                let cw = if is_sec {
                    &mut self.state.secondary_view.column_widths
                } else {
                    &mut self.state.main_view.column_widths
                };
                match resize.column.as_str() {
                    "name" => cw.name = new_width,
                    "date" => cw.date = new_width,
                    "type" => cw.type_col = new_width,
                    "size" => cw.size = new_width,
                    "miller_col1" => cw.miller_col1 = new_width.clamp(120.0, 640.0),
                    "miller_col2" => cw.miller_col2 = new_width.clamp(150.0, 800.0),
                    "miller_col3" => cw.miller_col3 = new_width.clamp(160.0, 900.0),
                    _ => {}
                }
            }
        }
    }

    /// End a column resize operation. Called from on_mouse_up.
    pub fn end_column_resize(&mut self) {
        self.column_resize = None;
    }

    // ─────────────────────────────────────────────────────────────────────────
    // Drag and drop handling
    // ─────────────────────────────────────────────────────────────────────────

    /// Start dragging selected items from the given position.
    /// Handle left mouse-down on an item row/card/tile across all 5 views:
    /// - Double-click opens the file or navigates into the directory.
    /// - Single-click selects the item (preserving multi-selection if dragging an already-selected group)
    ///   and records a drag candidate so moving >= 6px starts an internal/external file drag!
    pub fn handle_item_mouse_down(
        &mut self,
        pane_focus: crate::core::navigation_manager::PaneFocus,
        idx: usize,
        path: FilesPath,
        is_dir: bool,
        click_count: usize,
        pos: gpui::Point<f32>,
        modifiers: gpui::Modifiers,
        cx: &mut Context<Self>,
    ) {
        self.focus_pane(pane_focus, cx);
        if self.state.pane_view(pane_focus).renaming_index.is_some() {
            self.commit_rename(cx);
        }
        if click_count == 2 {
            self.state.main_view.drag_state.pending_candidate = None;
            if is_dir {
                self.navigate_pane(path, pane_focus, cx);
            } else {
                self.open_item_in_pane(pane_focus, idx, cx);
            }
            return;
        }

        // Honor single-click & Ctrl-click folder preferences from Settings → Actions
        if click_count == 1 {
            let (
                single_file,
                single_folder,
                single_col_folder,
                open_folder_new_tab,
                ctrl_folder_action,
            ) = {
                let actions = &self.state.settings.read(cx).config().actions;
                (
                    actions.open_files_with_single_click,
                    actions.open_folders_with_single_click,
                    actions.open_folders_in_columns_with_single_click,
                    actions.open_folders_in_new_tab,
                    actions.ctrl_click_folder_action.clone(),
                )
            };
            if is_dir && modifiers.control && !modifiers.shift {
                match ctrl_folder_action.as_str() {
                    "new_tab" => {
                        self.open_in_new_tab(path, cx);
                        return;
                    }
                    "new_pane" => {
                        self.open_in_secondary_pane(path, cx);
                        return;
                    }
                    _ => {}
                }
            }
            if !modifiers.shift && !modifiers.control && !modifiers.alt {
                let in_columns = matches!(
                    self.state.pane_view(pane_focus).view_mode,
                    crate::config::config::ViewMode::Columns
                );
                if is_dir && (single_folder || (in_columns && single_col_folder)) {
                    if open_folder_new_tab {
                        self.open_in_new_tab(path, cx);
                    } else {
                        self.navigate_pane(path, pane_focus, cx);
                    }
                    return;
                }
                if !is_dir && single_file {
                    self.open_item_in_pane(pane_focus, idx, cx);
                    return;
                }
            }
        }

        // In Tree view mode, single-clicking a folder selects and expands it when collapsed,
        // or collapses and deselects it when already expanded.
        if click_count == 1
            && is_dir
            && !modifiers.shift
            && !modifiers.control
            && matches!(
                self.state.pane_view(pane_focus).view_mode,
                crate::config::config::ViewMode::Tree
            )
        {
            let folder_pb = path.as_path().to_path_buf();
            let was_expanded = self
                .state
                .pane_view(pane_focus)
                .tree_expanded_paths
                .contains(&folder_pb);
            if was_expanded {
                {
                    let pv = self.state.pane_view_mut(pane_focus);
                    pv.selected_indices.clear();
                    pv.selection_anchor_index = None;
                    pv.last_clicked_index = None;
                }
                self.clear_selection(cx);
                self.toggle_tree_folder(pane_focus, folder_pb, cx);
                return;
            } else {
                self.select_item_in_pane(pane_focus, idx, false, false, cx);
                self.toggle_tree_folder(pane_focus, folder_pb, cx);
                self.state
                    .main_view
                    .record_drag_candidate(pane_focus, idx, pos);
                return;
            }
        }

        let already_in_multi_selection = {
            let pv = self.state.pane_view(pane_focus);
            pv.selected_indices.len() > 1
                && pv.selected_indices.contains(&idx)
                && !modifiers.shift
                && !modifiers.control
        };

        if !already_in_multi_selection {
            self.select_item_in_pane(pane_focus, idx, modifiers.shift, modifiers.control, cx);
        } else {
            self.state.pane_view_mut(pane_focus).last_clicked_index = Some(idx);
        }

        // Record drag candidate on main_view.drag_state
        self.state
            .main_view
            .record_drag_candidate(pane_focus, idx, pos);
    }

    /// Update global or item-level file drag on mouse move.
    /// Promotes `pending_candidate` into an active `DragState` once movement exceeds 6px,
    /// highlights hovered folder targets, and triggers native OS drag-and-drop (`SHDoDragDrop` / `CF_HDROP`
    /// on Windows, `dragon-drop` / `text/uri-list` on Linux/macOS) when dragging out of the window!
    pub fn update_file_drag_move(
        &mut self,
        pos: gpui::Point<f32>,
        modifiers: gpui::Modifiers,
        hovered_folder: Option<(FilesPath, String)>,
        cx: &mut Context<Self>,
    ) {
        // 1. Check if a pending candidate crosses the 6px drag threshold
        if !self.state.main_view.drag_state.is_dragging {
            if let Some((src_pane, anchor_idx, start_pos)) =
                self.state.main_view.drag_state.pending_candidate
            {
                let dist = (pos.x - start_pos.x).hypot(pos.y - start_pos.y);
                if dist >= crate::ui::views::main_view_selection::FILE_DRAG_THRESHOLD_PX {
                    let (indices, paths) = {
                        let pv = self.state.pane_view(src_pane);
                        let mut idxs: Vec<usize> = pv.selected_indices.iter().copied().collect();
                        if !idxs.contains(&anchor_idx) {
                            idxs.push(anchor_idx);
                        }
                        idxs.sort_unstable();
                        let ps: Vec<FilesPath> = idxs
                            .iter()
                            .filter_map(|&i| pv.items.get(i))
                            .map(|it| it.path.clone())
                            .collect();
                        (idxs, ps)
                    };
                    if !paths.is_empty() {
                        // Filee-style Radial Dial trigger: Ctrl+Drag (Win/Linux) or Alt+Drag (macOS)
                        let trigger_mod = if cfg!(target_os = "macos") {
                            modifiers.alt
                        } else {
                            modifiers.control
                        };
                        let mode = self
                            .state
                            .settings
                            .read(cx)
                            .config
                            .experimental
                            .file_tools_trigger_mode
                            .as_str();
                        if trigger_mod && matches!(mode, "both" | "radial") {
                            let std_paths: Vec<std::path::PathBuf> =
                                paths.iter().map(|p| p.as_path().to_path_buf()).collect();
                            if !crate::core::file_tools::radial_menu_for_paths(&std_paths)
                                .is_empty()
                            {
                                self.state.main_view.drag_state =
                                    crate::ui::views::types::DragState::default();
                                self.open_radial_dial(gpui::point(px(pos.x), px(pos.y)), std_paths, cx);
                                return;
                            }
                        }
                        self.state.main_view.drag_state = crate::ui::views::types::DragState {
                            indices,
                            paths,
                            source_pane: src_pane,
                            start: start_pos,
                            current: pos,
                            is_copy: modifiers.control,
                            is_link: modifiers.alt,
                            is_dragging: true,
                            pending_candidate: None,
                            pending_path_candidate: None,
                            hovered_target_folder: None,
                            hovered_target_label: None,
                            os_drag_dispatched: false,
                            anim_progress: 0.0,
                        };
                    }
                }
            } else if let Some((src_pane, cand_path, start_pos)) =
                self.state.main_view.drag_state.pending_path_candidate.clone()
            {
                let dist = (pos.x - start_pos.x).hypot(pos.y - start_pos.y);
                if dist >= crate::ui::views::main_view_selection::FILE_DRAG_THRESHOLD_PX {
                    self.state.main_view.drag_state = crate::ui::views::types::DragState {
                        indices: Vec::new(),
                        paths: vec![cand_path],
                        source_pane: src_pane,
                        start: start_pos,
                        current: pos,
                        is_copy: modifiers.control,
                        is_link: modifiers.alt,
                        is_dragging: true,
                        pending_candidate: None,
                        pending_path_candidate: None,
                        hovered_target_folder: None,
                        hovered_target_label: None,
                        os_drag_dispatched: false,
                        anim_progress: 0.0,
                    };
                }
            }
        }

        if !self.state.main_view.drag_state.is_dragging {
            return;
        }

        self.state.main_view.drag_state.current = pos;
        self.state.main_view.drag_state.is_link = modifiers.alt;

        // Filter out hovered_folder if it is one of the dragged folders itself
        let valid_target = hovered_folder.as_ref().filter(|(target_path, _)| {
            !self
                .state
                .main_view
                .drag_state
                .paths
                .iter()
                .any(|p| p == target_path)
        });

        // Default to Copy if Ctrl is held OR if target is on a different drive root (unless Shift held)
        let mut is_copy = modifiers.control;
        if let Some((target_path, target_label)) = valid_target {
            if !modifiers.shift
                && let Some(first_src) = self.state.main_view.drag_state.paths.first() {
                    let src_root = first_src.to_string_lossy();
                    let dst_root = target_path.to_string_lossy();
                    if src_root.get(0..2) != dst_root.get(0..2) {
                        is_copy = true;
                    }
                }
            self.state.main_view.drag_state.hovered_target_folder = Some(target_path.clone());
            self.state.main_view.drag_state.hovered_target_label = Some(target_label.clone());
        } else {
            self.state.main_view.drag_state.hovered_target_folder = None;
            self.state.main_view.drag_state.hovered_target_label = None;
        }
        self.state.main_view.drag_state.is_copy = is_copy;

        // 2. Check if cursor is dragging out of the window boundary -> launch native OS drag-and-drop!
        let win_w = f32::from(self.state.last_window_size.width).max(400.0);
        let win_h = f32::from(self.state.last_window_size.height).max(300.0);
        let near_outside = pos.x <= 8.0
            || pos.y <= 8.0
            || pos.x >= win_w - 8.0
            || pos.y >= win_h - 8.0;
        if near_outside && !self.state.main_view.drag_state.os_drag_dispatched {
            self.dispatch_native_os_file_drag(cx);
            return;
        }

        cx.notify();
    }

    /// Defer native OS drag-and-drop (`SHDoDragDrop`) onto the next main-thread message loop turn
    /// so all GPUI `AppCell`, `Window`, and `WindowsWindowInner` borrows have completely unwound
    /// before the modal OLE drag loop runs.
    pub fn dispatch_native_os_file_drag(&mut self, cx: &mut Context<Self>) {
        if self.state.main_view.drag_state.os_drag_dispatched {
            return;
        }
        let paths = self.state.main_view.drag_state.paths.clone();
        if paths.is_empty() {
            return;
        }
        let is_copy = self.state.main_view.drag_state.is_copy;
        let hwnd = self.state.window_hwnd;

        self.state.main_view.drag_state = crate::ui::views::types::DragState::default();
        cx.notify();

        cx.spawn(async move |this, cx| {
            let dropped = crate::platform::shell::start_native_os_file_drag(
                &paths, is_copy, hwnd,
            );
            let elevated = !dropped && crate::platform::shell::is_process_elevated();
            let _ = this.update(cx, |this, cx| {
                if dropped {
                    this.refresh(cx);
                } else {
                    if elevated {
                        this.state.status_center.push_notification(
                            "Drag & Drop Blocked by Admin Mode".to_string(),
                            "Files is running as Administrator. Windows UIPI blocks drag-and-drop to standard apps (Explorer, Taskbar, Browsers). Restart without Admin privileges.".to_string(),
                            crate::ui::components::status_center::ToastSeverity::Warning,
                            None,
                        );
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Execute a file/folder transfer (Copy, Move, or Shortcut) from drag-and-drop or external drop.
    pub fn execute_drag_drop_transfer(
        &mut self,
        sources: Vec<std::path::PathBuf>,
        dest_dir: std::path::PathBuf,
        is_copy: bool,
        is_link: bool,
        cx: &mut Context<Self>,
    ) {
        let filtered_sources: Vec<std::path::PathBuf> = sources
            .into_iter()
            .filter(|src| src != &dest_dir && src.parent() != Some(dest_dir.as_path()))
            .collect();
        if filtered_sources.is_empty() || !dest_dir.is_dir() {
            return;
        }

        if is_link {
            // Create shortcuts (.lnk on Windows, symlink on Unix) in dest_dir
            for src in &filtered_sources {
                if let Some(name) = src.file_name() {
                    #[cfg(unix)]
                    {
                        let link_dest = dest_dir.join(name);
                        let _ = std::os::unix::fs::symlink(src, &link_dest);
                    }
                    #[cfg(windows)]
                    {
                        let lnk_path = dest_dir.join(format!("{}.lnk", name.to_string_lossy()));
                        let _ = crate::core::shortcut_service::ShortcutService::create_shortcut(
                            crate::core::shortcut_service::ShortcutOptions::new(
                                FilesPath::new(src),
                                FilesPath::new(lnk_path),
                            ),
                        );
                    }
                }
            }
            self.refresh(cx);
            return;
        }

        let progress_engine = self.state.progress_engine.clone();
        let this_weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let total = filtered_sources.len();
        let dest_name = dest_dir
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| dest_dir.to_string_lossy().to_string());

        self.state.status_center.push_notification(
            format!(
                "{} {} item{}",
                if is_copy { "Copying" } else { "Moving" },
                total,
                if total == 1 { "" } else { "s" }
            ),
            format!("Destination: {}", dest_name),
            crate::ui::components::status_center::ToastSeverity::Info,
            None,
        );
        cx.notify();

        let (conflict_tx, mut conflict_rx) =
            tokio::sync::mpsc::unbounded_channel::<crate::core::transfer::ConflictPromptRequest>();
        let weak_conflict = cx.weak_entity();
        let mut async_cx_conflict = cx.to_async();
        cx.foreground_executor()
            .spawn(async move {
                while let Some(req) = conflict_rx.recv().await {
                    if weak_conflict
                        .update(&mut async_cx_conflict, |this, cx| {
                            this.present_conflict_request(req, cx);
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .detach();

        cx.foreground_executor()
            .spawn(async move {
                use crate::core::progress::OpKind;
                use crate::core::transfer::{
                    run_copy_job_interactive_rt, run_move_job_interactive_rt, TransferOutcome,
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
                    run_copy_job_interactive_rt(
                        progress_engine.clone(),
                        job_id,
                        filtered_sources,
                        dest_dir,
                        Some(conflict_tx),
                    )
                    .await
                } else {
                    run_move_job_interactive_rt(
                        progress_engine.clone(),
                        job_id,
                        filtered_sources,
                        dest_dir,
                        Some(conflict_tx),
                    )
                    .await
                };
                match outcome {
                    TransferOutcome::Done => progress_engine.complete_job(job_id).await,
                    TransferOutcome::Cancelled => {}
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
    }

    /// Handle external files dropped from another OS application (`gpui::ExternalPaths`) into `files-rs`.
    pub fn handle_external_paths_drop(
        &mut self,
        external_paths: &[std::path::PathBuf],
        target_folder_override: Option<FilesPath>,
        modifiers: gpui::Modifiers,
        cx: &mut Context<Self>,
    ) {
        if external_paths.is_empty() {
            return;
        }
        let pane_focus = self.state.active_pane_focus();
        let dest_dir = target_folder_override
            .or_else(|| self.state.main_view.drag_state.hovered_target_folder.clone())
            .unwrap_or_else(|| self.state.pane_view(pane_focus).primary_path.clone())
            .as_path()
            .to_path_buf();

        let is_copy = !modifiers.shift; // External drops default to Copy unless Shift is held
        let is_link = modifiers.alt;
        self.execute_drag_drop_transfer(external_paths.to_vec(), dest_dir, is_copy, is_link, cx);
    }

    pub fn start_drag(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        let indices: Vec<usize> = self.state.main_view.selected_indices.iter().copied().collect();
        if indices.is_empty() {
            return;
        }
        use gpui::Point;
        self.state.main_view.drag_start(indices, Point::new(x, y));
        cx.notify();
    }

    pub fn update_drag(&mut self, x: f32, y: f32, is_copy: bool, cx: &mut Context<Self>) {
        use gpui::Point;
        self.state.main_view.drag_update(Point::new(x, y), is_copy);
        cx.notify();
    }

    pub fn end_drag(
        &mut self,
        x: f32,
        y: f32,
        explicit_target: Option<(FilesPath, String)>,
        cx: &mut Context<Self>,
    ) {
        use gpui::Point;
        tracing::info!(
            "drop: end_drag x={} explicit={:?} hovered={:?}",
            x,
            explicit_target.as_ref().map(|(p, _)| p.to_string_lossy().to_string()),
            self.state.main_view.drag_state.hovered_target_folder.as_ref().map(|p| p.to_string_lossy().to_string())
        );
        let point = Point::new(x, y);
        self.state.main_view.drag_state.pending_candidate = None;
        self.state.main_view.drag_state.pending_path_candidate = None;

        if !self.state.main_view.drag_state.is_dragging {
            return;
        }

        let is_copy = self.state.main_view.drag_state.is_copy;
        let is_link = self.state.main_view.drag_state.is_link;
        let src_pane = self.state.main_view.drag_state.source_pane;
        let sources: Vec<std::path::PathBuf> = self
            .state
            .main_view
            .drag_state
            .paths
            .iter()
            .map(|p| p.as_path().to_path_buf())
            .collect();

        // 1. Check if hovering a specific target folder (in any view, sidebar, or breadcrumb)
        // An explicit target (e.g. the sidebar row under the cursor at release)
        // wins over hover history, which may never have been set.
        let mut target_dir: Option<std::path::PathBuf> = explicit_target
            .as_ref()
            .map(|(p, _)| p.as_path().to_path_buf())
            .or_else(|| {
                self.state
                    .main_view
                    .drag_state
                    .hovered_target_folder
                    .as_ref()
                    .map(|p| p.as_path().to_path_buf())
            });

        // 2. Fallback to geometric drop target check — only inside the file-view
        // content area. A release over the sidebar (or any other chrome) with no
        // explicitly hovered folder must NEVER resolve to a guessed folder;
        // that misfire moves files to unexpected locations.
        if target_dir.is_none() {
            let content_left = if self.state.sidebar_visible {
                self.state.sidebar.width
            } else {
                0.0
            };
            if x >= content_left {
                let visible = self.state.main_view.visible_items_rc();
                if let Some(target_idx) = self.state.main_view.get_drop_target(point, &visible)
                    && let Some(target_item) = self.state.main_view.items.get(target_idx) {
                        target_dir = Some(target_item.path.as_path().to_path_buf());
                    }
            }
        }

        // 3. Check if dropped into the opposite pane in Dual-Pane mode
        if target_dir.is_none()
            && self.state.main_view.pane_type == crate::ui::views::main_view::PaneType::Dual
        {
            let win_w = f32::from(self.state.last_window_size.width).max(800.0);
            let sidebar_w = if self.state.sidebar_visible {
                self.state.sidebar.width
            } else {
                0.0
            };
            let split_x =
                sidebar_w + (win_w - sidebar_w) * self.state.main_view.dual_pane_ratio.clamp(0.2, 0.8);
            if src_pane == crate::core::navigation_manager::PaneFocus::Primary && x > split_x {
                target_dir = Some(self.state.secondary_view.primary_path.as_path().to_path_buf());
            } else if src_pane == crate::core::navigation_manager::PaneFocus::Secondary
                && x > sidebar_w
                && x < split_x
            {
                target_dir = Some(self.state.main_view.primary_path.as_path().to_path_buf());
            }
        }

        // 4. Check if dropped onto the Bottom Shelf Pane
        let win_h = f32::from(self.state.last_window_size.height).max(600.0);
        if target_dir.is_none() && self.state.main_view.shelf_visible && y >= win_h - 215.0 {
            for p in &self.state.main_view.drag_state.paths.clone() {
                if !self.state.main_view.shelf_items.iter().any(|s| &s.path == p) {
                    let meta = std::fs::metadata(p.as_path()).ok();
                    let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
                    let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                    let name = p
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| p.to_string_lossy().to_string());
                    self.state
                        .main_view
                        .shelf_items
                        .push(crate::ui::views::types::ShelfItem {
                            path: p.clone(),
                            name,
                            is_dir,
                            size,
                        });
                }
            }
            self.state.main_view.drag_end();
            cx.notify();
            return;
        }

        self.state.main_view.drag_end();

        if let Some(dest_dir) = target_dir {
            tracing::info!(
                "drag-drop: {} item(s) -> {} (copy={}, link={})",
                sources.len(),
                dest_dir.display(),
                is_copy,
                is_link
            );
            self.execute_drag_drop_transfer(sources, dest_dir, is_copy, is_link, cx);
        } else {
            tracing::info!("drag-drop: no target, drop cancelled");
        }
        cx.notify();
    }

    /// Cancel the current drag operation.
    pub fn cancel_drag(&mut self, cx: &mut Context<Self>) {
        self.state.main_view.drag_end();
        cx.notify();
    }

    /// Check if a drag operation is currently in progress.
    pub fn is_dragging(&self) -> bool {
        self.state.main_view.is_dragging()
    }

    /// Get the index of the item under the cursor for drop target highlighting.
    pub fn get_drag_drop_target(&self) -> Option<usize> {
        if !self.is_dragging() {
            return None;
        }
        let point = self.state.main_view.drag_state.current;
        let visible = self.state.main_view.visible_items_rc();
        self.state.main_view.get_drop_target(point, &visible)
    }

    // ─────────────────────────────────────────────────────────────────────────
    // Selection mode methods
    // ─────────────────────────────────────────────────────────────────────────

    /// Set the selection mode (Normal, Checkbox, or HoverSelect)
    pub fn set_selection_mode(
        &mut self,
        mode: crate::ui::views::main_view::SelectionMode,
        cx: &mut Context<Self>,
    ) {
        self.state.main_view.selection_mode = mode;
        cx.notify();
    }

    /// Get the current selection mode
    pub fn get_selection_mode(&self) -> crate::ui::views::main_view::SelectionMode {
        self.state.main_view.selection_mode.clone()
    }

    /// Cycle through selection modes: Normal → Checkbox → HoverSelect → Normal
    pub fn toggle_selection_checkboxes(&mut self, cx: &mut Context<Self>) {
        use crate::ui::views::main_view::SelectionMode;
        let new_mode = match self.state.main_view.selection_mode {
            SelectionMode::Checkbox => SelectionMode::Normal,
            _ => SelectionMode::Checkbox,
        };
        self.state.main_view.selection_mode = new_mode.clone();
        self.state.secondary_view.selection_mode = new_mode;
        let enabled = matches!(
            self.state.main_view.selection_mode,
            SelectionMode::Checkbox
        );
        let settings = self.state.settings.clone();
        settings.update(cx, move |s, _cx| {
            s.config.preferences.show_checkboxes_when_selecting = enabled;
            let _ = s.config.save();
        });
        cx.notify();
    }

    /// Cycle through selection modes: Normal → Checkbox → HoverSelect → Normal
    pub fn cycle_selection_mode(&mut self, cx: &mut Context<Self>) {
        use crate::ui::views::main_view::SelectionMode;
        let next = match self.state.main_view.selection_mode {
            SelectionMode::Normal => SelectionMode::Checkbox,
            SelectionMode::Checkbox => SelectionMode::HoverSelect,
            SelectionMode::HoverSelect => SelectionMode::Normal,
        };
        self.state.main_view.selection_mode = next;
        cx.notify();
    }

    /// Handle item hover for hover selection mode
    pub fn handle_item_hover(&mut self, index: usize, cx: &mut Context<Self>) {
        let pane_focus = self.state.active_pane_focus();
        let hover_pref = self
            .state
            .settings
            .read(cx)
            .config()
            .actions
            .select_files_on_hover;
        let in_hover_mode = matches!(
            self.state.pane_view(pane_focus).selection_mode,
            crate::ui::views::main_view::SelectionMode::HoverSelect
        );
        if (in_hover_mode || hover_pref) && !self.state.main_view.drag_state.is_dragging {
            {
                let view = self.state.pane_view_mut(pane_focus);
                view.selected_indices.clear();
                view.selected_indices.insert(index);
            }
            self.sync_pane_selection_model(pane_focus, cx);
            cx.notify();
        }
    }

    /// Toggle checkbox selection for an item
    pub fn toggle_checkbox_selection(&mut self, index: usize, cx: &mut Context<Self>) {
        let pane_focus = self.state.active_pane_focus();
        {
            let view = self.state.pane_view_mut(pane_focus);
            if view.selected_indices.contains(&index) {
                view.selected_indices.remove(&index);
            } else {
                view.selected_indices.insert(index);
            }
        }
        self.sync_pane_selection_model(pane_focus, cx);
        if self.state.picker.is_some() {
            self.sync_picker_name_from_selection();
        }
        cx.notify();
    }

    /// Select item by index, respecting current selection mode
    pub fn select_item_mode_aware(
        &mut self,
        index: usize,
        shift: bool,
        ctrl: bool,
        cx: &mut Context<Self>,
    ) {
        // If in checkbox mode and ctrl not held, clear selection first
        if matches!(
            self.state.main_view.selection_mode,
            crate::ui::views::main_view::SelectionMode::Checkbox
        ) && !ctrl
        {
            self.state.main_view.selected_indices.clear();
        }
        self.select_item(index, shift, ctrl, cx);
    }

    /// Select an item by keyboard delta (Arrow keys + Shift, Home/End).
    /// Positive delta = forward (down), negative = backward (up).
    /// Large delta (isize::MIN/MAX) = first/last item.
    pub fn select_item_by_keyboard(&mut self, delta: isize, extend: bool, cx: &mut Context<Self>) {
        let item_count = self.state.main_view.items.len();
        if item_count == 0 {
            return;
        }

        // Determine new index based on current last_clicked_index
        let current = self
            .state
            .main_view
            .last_clicked_index
            .unwrap_or(0)
            .min(item_count.saturating_sub(1));

        let new_idx = if delta == isize::MIN {
            // Home: first item
            0
        } else if delta == isize::MAX {
            // End: last item
            item_count.saturating_sub(1)
        } else {
            (current as isize + delta).clamp(0, item_count.saturating_sub(1) as isize) as usize
        };

        self.select_item(new_idx, extend, false, cx);
        self.state.main_view.last_clicked_index = Some(new_idx);
    }

    /// Update the details pane cache asynchronously on the background executor (zero UI thread blocking).
    pub(crate) fn update_details_cache_from_path(&mut self, path: &FilesPath, cx: &mut Context<Self>) {
        let mut cache = DetailsPaneCache::default();
        cache.tags = self
            .state
            .main_view
            .tags_cache
            .get(&path.to_string_lossy().to_string())
            .cloned()
            .unwrap_or_default();
        cache.folder_subfolders = self.state.main_view.details_cache.folder_subfolders;
        cache.folder_files = self.state.main_view.details_cache.folder_files;
        cache.folder_total_size = self.state.main_view.details_cache.folder_total_size;
        self.state.main_view.details_cache = cache;

        let req_id = self.state.main_view.preview_request_id;
        let inspector_hooks: Vec<files_core::hooks::CustomHook> = self
            .state
            .settings
            .read(cx)
            .config()
            .preferences
            .custom_hooks
            .iter()
            .filter(|h| {
                h.kind == files_core::hooks::HookKind::InspectorRow
                    && h.matches_path(path.as_path())
            })
            .cloned()
            .collect();
        if !inspector_hooks.is_empty() {
            let hp = path.as_path().to_path_buf();
            let bg_hooks = cx.background_executor().spawn(async move {
                let mut rows = Vec::with_capacity(inspector_hooks.len());
                for h in inspector_hooks {
                    if let Ok(out) = h.execute_for_path(&hp) {
                        let val = out.lines().next().unwrap_or("").trim().to_string();
                        if !val.is_empty() {
                            rows.push((h.name, val));
                        }
                    }
                }
                rows
            });
            cx.spawn(move |weak: WeakEntity<Self>, cx: &mut AsyncApp| {
                let mut async_cx = cx.clone();
                async move {
                    let rows = bg_hooks.await;
                    if !rows.is_empty() {
                        let _ = weak.update(&mut async_cx, |this, cx| {
                            if this.state.main_view.preview_request_id == req_id {
                                this.state.main_view.details_cache.hook_rows = rows;
                                cx.notify();
                            }
                        });
                    }
                }
            })
            .detach();
        }
        let path_clone = path.clone();
        let mut async_cx = cx.to_async();
        let this_weak = cx.weak_entity();

        let bg = cx.background_executor().spawn(async move {
            let ext_props = ExtendedMetadataExtractor::extract(&path_clone).ok();
            let commit_info = crate::domain::git_service::GitService::get_last_commit(&path_clone);
            let (mime_type, _) = crate::storage::preview_service::detect_mime_and_extension(&path_clone);
            (ext_props, commit_info, mime_type)
        });

        cx.foreground_executor()
            .spawn(async move {
                let (ext_props, commit_info, mime_type) = bg.await;
                this_weak
                    .update(&mut async_cx, |this, cx| {
                        if this.state.main_view.preview_request_id != req_id {
                            return;
                        }
                        this.state.main_view.details_cache.mime_type = Some(mime_type);
                        if let Some(props) = ext_props {
                            if let Some((w, h)) = props.dimensions {
                                this.state.main_view.details_cache.exif_dimensions =
                                    Some(format!("{} × {}", w, h));
                            }
                            this.state.main_view.details_cache.exif_camera = props.camera_model;
                            this.state.main_view.details_cache.exif_date = props.exif_date;
                            this.state.main_view.details_cache.exif_iso = props.iso.map(|v| format!("ISO {}", v));
                            this.state.main_view.details_cache.exif_aperture = props.aperture;
                            this.state.main_view.details_cache.exif_exposure = props.exposure_time;
                            this.state.main_view.details_cache.exif_focal_length = props.focal_length;
                            this.state.main_view.details_cache.exif_lens = props.lens_model;
                            if let Some(dur) = props.duration {
                                let total_secs = dur.as_secs();
                                let mins = total_secs / 60;
                                let secs = total_secs % 60;
                                let fmt_dur = format!("{}:{:02}", mins, secs);
                                this.state.main_view.details_cache.audio_duration =
                                    Some(fmt_dur.clone());
                                this.state.main_view.details_cache.video_duration = Some(fmt_dur);
                            }
                        }
                        if let Some(commit) = commit_info {
                            this.state.main_view.details_cache.git_commit_author =
                                Some(commit.author);
                            this.state.main_view.details_cache.git_commit_date = Some(commit.date);
                            this.state.main_view.details_cache.git_commit_message =
                                Some(commit.message);
                        }
                        cx.notify();
                    })
                    .ok();
            })
            .detach();
    }

}
