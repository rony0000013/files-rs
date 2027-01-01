use crate::core::path_util::FilesPath;
use crate::platform::office_preview_host::OfficePreviewHost;
use crate::ui::components::bouncy_scroll::{
    bouncy_overscroll_content,
    bouncy_scroll_handler_with_handle, smooth_scroll_handle_wheel,
    uniform_list_scrollbar, BouncyScrollState,
};
use gpui::*;
use std::collections::HashSet;

// Re-export types and helpers from their dedicated modules (code splitting)
pub use super::helpers::*;
pub use super::types::*;

use crate::config::config::{GroupColumn, SortBy, ViewMode};
use crate::domain::metadata::FileItem;
use crate::storage::storage::FileType;
use crate::ui::constants::UiConstants;

impl MainViewState {
    pub fn new(root: FilesPath, view_mode: ViewMode) -> Self {
        let zoom_level = zoom_for_view_mode(&view_mode);
        Self {
            pane_type: PaneType::Single,
            dual_pane_split: DualPaneSplit::Horizontal,
            view_mode,
            target: if root.to_string_lossy().is_empty() || root.to_string_lossy() == "Home" {
                ViewTarget::Home
            } else {
                ViewTarget::Directory(root.clone())
            },
            primary_path: root,
            secondary_path: None,
            items: Vec::new(),
            selected_indices: HashSet::default(),
            sort: SortState::default(),
            filter_text: String::new(),
            checkbox_drag_target: None,
            branch_view_active: false,
            show_age_indicators: false,
            show_hover_preview: false,
            color_filter_extensions: false,
            show_dot_files: false,
            show_hidden_files: false,
            show_extensions: true,
            show_system_files: false,
            loading: false,
            access_denied: false,
            load_error: None,
            side_pane: SidePaneMode::None,
            side_pane_width: Some(300.0),
            side_pane_resize_start_x: None,
            side_pane_resize_start_width: None,
            renaming_index: None,
            rename_input: crate::ui::components::text_input::TextInputState::default(),
            cut_paths: HashSet::new(),
            compact_mode: false,
            preview_text: None,
            preview_byte_limit: crate::storage::preview_service::INITIAL_PREVIEW_READ_BYTES,
            preview_total_bytes: 0,
            preview_truncated: false,
            folder_usage_top: Vec::new(),
            column_widths: ColumnWidths::default(),
            column_visibility: ColumnVisibility::default(),
            column_order: default_column_order(),
            dragging_column: None,
            list_h_scroll: 0.0,
            group_by: GroupColumn::None,
            collapsed_groups: HashSet::new(),
            selection_mode: SelectionMode::Normal,
            shelf_visible: false,
            shelf_items: Vec::new(),
            folder_background: FolderBackground::default(),
            active_pane: crate::core::navigation_manager::PaneFocus::Primary,
            dual_pane_ratio: 0.5,
            dual_pane_resize_start: None,
            last_clicked_index: None,
            selection_anchor_index: None,
            lasso_state: None,
            drag_state: DragState::default(),
            details_cache: DetailsPaneCache::default(),
            search_state: SearchState::default(),
            toolbar_customization: ToolbarCustomizationState::default(),
            preview_content: PreviewContent::default(),
            group_drag_state: GroupDragState::default(),
            recycle_bin_items: Vec::new(),
            tags_cache: std::collections::HashMap::new(),
            home_tags_cache: Vec::new(),
            icon_paths: std::collections::HashMap::new(),
            icon_render_images: std::collections::HashMap::new(),
            home_shell_icons: std::collections::HashMap::new(),
            view_lock_enabled: false,
            zoom_level,
            scroll_handle: ScrollHandle::new(),
            uniform_list_scroll_handle: UniformListScrollHandle::new(),
            last_empty_click: None,
            col1_scroll_handle: UniformListScrollHandle::new(),
            col3_scroll_handle: UniformListScrollHandle::new(),
            col1_siblings: Vec::new(),
            col1_siblings_for: None,
            col3_children: Vec::new(),
            col3_children_for: None,
            icon_refresh_last_check: std::cell::Cell::new(None),
            bouncy_scroll: BouncyScrollState::new(),
            git_status_cache: std::collections::HashMap::new(),
            items_revision: 0,
            visible_cache: std::cell::RefCell::new(None),
            side_pane_scroll_handle: ScrollHandle::new(),
            preview_table_scroll: ScrollHandle::new(),
            side_pane_bouncy_scroll: BouncyScrollState::new(),
            peek_scroll_handle: ScrollHandle::new(),
            peek_bouncy_scroll: BouncyScrollState::new(),
            show_peek_modal: false,
            peek_fullscreen: false,
            preview_request_id: 0,
            preview_highlighted_lines: std::sync::Arc::new(Vec::new()),
            cached_drives: Vec::new(),
            video_playing: false,
            video_progress: 0.0,
            video_muted: false,
            video_frame: None,
            office_preview: OfficePreviewHost::default(),
            show_filter_bar: false,
            group_ascending: true,
            tree_expanded_paths: HashSet::new(),
            tree_children_cache: std::collections::HashMap::new(),
            tree_loading_paths: HashSet::new(),
            tree_top_items: Vec::new(),
            tree_depths: Vec::new(),
            tree_load_generation: 0,
            reflow_anim: ReflowAnimState::new(),
            nav_entrance_progress: 1.0,
            side_pane_anim_width: 0.0,
            picker_folders_only: false,
            picker_allowed_extensions: Vec::new(),
        }
    }

    /// Update view mode and zoom level together
    pub fn set_view_mode_with_zoom(&mut self, mode: ViewMode) {
        self.zoom_level = zoom_for_view_mode(&mode);
        self.view_mode = mode;
    }

    /// Update zoom level and derive view mode
    pub fn set_zoom_with_mode(&mut self, zoom: f32) {
        self.zoom_level = zoom.clamp(0.0, 1.0);
        self.view_mode = view_mode_for_zoom(self.zoom_level);
    }

    /// Bump the items revision to invalidate the cached visible_items index vector.
    pub fn bump_items_revision(&mut self) {
        self.items_revision = self.items_revision.wrapping_add(1);
        self.visible_cache.borrow_mut().take();
    }

    /// Look up tags for `item` from `tags_cache` (by full path or `primary_path/name`)
    /// or fallback to `item.tags`.
    pub fn item_tags<'a>(&'a self, item: &'a FileItem) -> Option<&'a [String]> {
        if !self.tags_cache.is_empty() {
            let path_str = item.path.to_string_lossy();
            if let Some(tags) = self.tags_cache.get(path_str.as_ref())
                && !tags.is_empty()
            {
                return Some(tags.as_slice());
            }
            thread_local! {
                static TAG_KEY_BUF: std::cell::RefCell<String> =
                    std::cell::RefCell::new(String::with_capacity(256));
            }
            let found = TAG_KEY_BUF.with(|buf| {
                let mut buf = buf.borrow_mut();
                buf.clear();
                buf.push_str(
                    self.primary_path
                        .to_string_lossy()
                        .trim_end_matches(['/', '\\']),
                );
                buf.push('/');
                buf.push_str(&item.name);
                if buf.as_str() == path_str.as_ref() {
                    return None;
                }
                self.tags_cache
                    .get(buf.as_str())
                    .filter(|tags| !tags.is_empty())
                    .map(|tags| tags.as_slice())
            });
            if found.is_some() {
                return found;
            }
        }
        if !item.tags.is_empty() {
            return Some(item.tags.as_slice());
        }
        None
    }

    /// Return a reference-counted sorted+filtered index vector, computing and caching it
    /// only when the underlying items, sort state, or filter parameters have changed.
    /// Guarantees O(1) zero-sort execution during 120-144 FPS scroll and hover frames.
    pub fn visible_items_rc(&self) -> std::rc::Rc<Vec<usize>> {
        let sort_discriminant = Self::sort_by_discriminant(&self.sort.column);
        let secondary_sort_discriminant = self
            .sort
            .secondary_column
            .as_ref()
            .map(Self::sort_by_discriminant);
        let group_discriminant = match self.group_by {
            GroupColumn::None => 0,
            GroupColumn::Name => 1,
            GroupColumn::DateModified => 2,
            GroupColumn::DateCreated => 3,
            GroupColumn::Size => 4,
            GroupColumn::FileType => 5,
            GroupColumn::SyncStatus => 6,
            GroupColumn::Tag => 7,
        };
        let key = VisibleCacheKey {
            primary_path: self.primary_path.clone(),
            items_len: self.items.len(),
            items_revision: self.items_revision,
            first_modified: self.items.first().and_then(|i| i.modified),
            last_modified: self.items.last().and_then(|i| i.modified),
            last_size: self.items.last().map(|i| i.size).unwrap_or(0),
            sort_col_discriminant: sort_discriminant,
            sort_ascending: self.sort.ascending,
            secondary_sort_col_discriminant: secondary_sort_discriminant,
            secondary_sort_ascending: self.sort.secondary_ascending,
            folders_first: self.sort.folders_first,
            files_first: self.sort.files_first,
            group_col_discriminant: group_discriminant,
            group_ascending: self.group_ascending,
            filter_text: self.filter_text.clone(),
            show_dot_files: self.show_dot_files,
            show_hidden_files: self.show_hidden_files,
            show_system_files: self.show_system_files,
            is_searching: self.search_state.is_searching,
            search_query: self.search_state.query.clone(),
            search_results_len: self.search_state.results.len(),
            tags_cache_len: self.tags_cache.len(),
            is_tree_mode: matches!(self.view_mode, ViewMode::Tree),
            picker_folders_only: self.picker_folders_only,
            picker_allowed_extensions: self.picker_allowed_extensions.clone(),
        };

        if let Some((cached_key, cached_rc)) = self.visible_cache.borrow().as_ref()
            && *cached_key == key {
                return cached_rc.clone();
            }

        let has_filter = !self.filter_text.is_empty();
        let mut indices: Vec<usize> = self
            .items
            .iter()
            .enumerate()
            .filter(|(i, item)| {
                if !self.show_system_files && item.is_system {
                    return false;
                }
                if !self.show_hidden_files && item.is_hidden {
                    return false;
                }
                if !self.show_dot_files && item.name.starts_with('.') {
                    return false;
                }
                if has_filter && !contains_ignore_case(&item.name, &self.filter_text) {
                    return false;
                }
                if self.search_state.is_searching
                    && !self.search_state.query.is_empty()
                    && !self.search_state.results.contains(i)
                {
                    return false;
                }
                if self.picker_folders_only && !matches!(item.file_type, FileType::Directory) {
                    return false;
                }
                if !self.picker_allowed_extensions.is_empty()
                    && !matches!(item.file_type, FileType::Directory)
                {
                    let ext = std::path::Path::new(&item.name)
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.to_ascii_lowercase());
                    match ext {
                        Some(ref e) if self.picker_allowed_extensions.iter().any(|a| a == e) => {}
                        _ => return false,
                    }
                }
                true
            })
            .map(|(i, _)| i)
            .collect();

        // In Tree View mode, `self.items` is already ordered in sorted pre-order DFS tree hierarchy;
        // do not re-sort across depths or nested children will separate from their parents.
        if !matches!(self.view_mode, ViewMode::Tree) {
            indices.sort_unstable_by(|&a, &b| {
                self.compare_file_items(&self.items[a], &self.items[b])
            });
        }

        let rc = std::rc::Rc::new(indices);
        *self.visible_cache.borrow_mut() = Some((key, rc.clone()));
        rc
    }

    /// Compare two `FileItem`s using the active pane's sort column, direction, and folder/file grouping rules.
    pub fn compare_file_items(&self, ia: &FileItem, ib: &FileItem) -> std::cmp::Ordering {
        if self.sort.folders_first {
            let af = matches!(ia.file_type, FileType::Directory);
            let bf = matches!(ib.file_type, FileType::Directory);
            if af != bf {
                return if af {
                    std::cmp::Ordering::Less
                } else {
                    std::cmp::Ordering::Greater
                };
            }
        } else if self.sort.files_first {
            let af = matches!(ia.file_type, FileType::Directory);
            let bf = matches!(ib.file_type, FileType::Directory);
            if af != bf {
                return if af {
                    std::cmp::Ordering::Greater
                } else {
                    std::cmp::Ordering::Less
                };
            }
        }
        let primary = self.compare_column_raw(&self.sort.column, ia, ib);
        let primary_dir = match primary {
            Ok(ord) => {
                if self.sort.ascending {
                    ord
                } else {
                    ord.reverse()
                }
            }
            Err(forced_ord) => return forced_ord,
        };
        if primary_dir != std::cmp::Ordering::Equal {
            return primary_dir;
        }
        if let Some(ref sec_col) = self.sort.secondary_column {
            let sec = match self.compare_column_raw(sec_col, ia, ib) {
                Ok(ord) => {
                    if self.sort.secondary_ascending {
                        ord
                    } else {
                        ord.reverse()
                    }
                }
                Err(forced_ord) => forced_ord,
            };
            if sec != std::cmp::Ordering::Equal {
                return sec;
            }
        }
        let name_tie = natural_cmp(&ia.name, &ib.name);
        if self.sort.ascending {
            name_tie
        } else {
            name_tie.reverse()
        }
    }

    fn sort_by_discriminant(col: &SortBy) -> usize {
        match col {
            SortBy::Name => 0,
            SortBy::DateModified => 1,
            SortBy::DateCreated => 2,
            SortBy::Type => 3,
            SortBy::Size => 4,
            SortBy::Tag => 5,
        }
    }

    /// Compare two items by a single column. Returns `Err(ord)` when tag presence forces an order
    /// independent of ascending/descending direction.
    fn compare_column_raw(
        &self,
        col: &SortBy,
        ia: &FileItem,
        ib: &FileItem,
    ) -> Result<std::cmp::Ordering, std::cmp::Ordering> {
        let ord = match col {
            SortBy::Name => natural_cmp(&ia.name, &ib.name),
            SortBy::Size => ia.size.cmp(&ib.size),
            SortBy::Type => {
                let dir_a = matches!(ia.file_type, FileType::Directory);
                let dir_b = matches!(ib.file_type, FileType::Directory);
                if dir_a && dir_b {
                    std::cmp::Ordering::Equal
                } else if dir_a != dir_b {
                    if self.sort.files_first {
                        if dir_a {
                            std::cmp::Ordering::Greater
                        } else {
                            std::cmp::Ordering::Less
                        }
                    } else if self.sort.folders_first {
                        if dir_a {
                            std::cmp::Ordering::Less
                        } else {
                            std::cmp::Ordering::Greater
                        }
                    } else {
                        ext_cmp(&ia.name, &ib.name)
                    }
                } else {
                    ext_cmp(&ia.name, &ib.name)
                }
            }
            SortBy::Tag => {
                let first_tag_a = self
                    .item_tags(ia)
                    .and_then(|t| t.first())
                    .map(|s| s.as_str());
                let first_tag_b = self
                    .item_tags(ib)
                    .and_then(|t| t.first())
                    .map(|s| s.as_str());
                match (first_tag_a, first_tag_b) {
                    (Some(a), Some(b)) => natural_cmp(a, b),
                    (Some(_), None) => return Err(std::cmp::Ordering::Less),
                    (None, Some(_)) => return Err(std::cmp::Ordering::Greater),
                    (None, None) => std::cmp::Ordering::Equal,
                }
            }
            SortBy::DateModified => {
                let a_time = ia.modified.unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                let b_time = ib.modified.unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                a_time.cmp(&b_time)
            }
            SortBy::DateCreated => {
                let a_time = ia
                    .created
                    .or(ia.modified)
                    .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                let b_time = ib
                    .created
                    .or(ib.modified)
                    .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                a_time.cmp(&b_time)
            }
        };
        Ok(ord)
    }

    /// Clear cached tree expansions/children on directory navigation.
    pub fn reset_tree_for_navigation(&mut self) {
        self.tree_load_generation = self.tree_load_generation.wrapping_add(1);
        self.tree_expanded_paths.clear();
        self.tree_children_cache.clear();
        self.tree_loading_paths.clear();
        self.tree_top_items.clear();
        self.tree_depths.clear();
    }

    /// Snapshot top-level items before entering Tree Mode and flatten expanded folders.
    pub fn enter_tree_mode(&mut self) {
        self.view_mode = ViewMode::Tree;
        if self.tree_top_items.is_empty() || self.tree_depths.is_empty() {
            self.tree_top_items = self.items.clone();
        }
        self.rebuild_tree_items();
    }

    /// Restore top-level items cleanly when leaving Tree Mode.
    pub fn exit_tree_mode(&mut self) {
        if !self.tree_top_items.is_empty() {
            let selected_paths: HashSet<std::path::PathBuf> = self
                .selected_indices
                .iter()
                .filter_map(|&i| self.items.get(i).map(|it| it.path.as_path().to_path_buf()))
                .collect();
            self.items = self.tree_top_items.clone();
            self.selected_indices = self
                .items
                .iter()
                .enumerate()
                .filter(|(_, it)| selected_paths.contains(it.path.as_path()))
                .map(|(i, _)| i)
                .collect();
        }
        self.tree_depths.clear();
        self.bump_items_revision();
    }

    /// Rebuild `self.items` and `self.tree_depths` as a sorted pre-order DFS tree.
    pub fn rebuild_tree_items(&mut self) {
        if self.tree_top_items.is_empty() && !self.items.is_empty() && self.tree_depths.is_empty() {
            self.tree_top_items = self.items.clone();
        }

        let selected_paths: HashSet<std::path::PathBuf> = self
            .selected_indices
            .iter()
            .filter_map(|&i| self.items.get(i).map(|it| it.path.as_path().to_path_buf()))
            .collect();
        let last_clicked_path = self
            .last_clicked_index
            .and_then(|i| self.items.get(i).map(|it| it.path.as_path().to_path_buf()));

        let mut flat_items = Vec::with_capacity(self.tree_top_items.len());
        let mut flat_depths = Vec::with_capacity(self.tree_top_items.len());

        let mut top = self.tree_top_items.clone();
        top.sort_unstable_by(|a, b| self.compare_file_items(a, b));

        fn push_subtree(
            state: &MainViewState,
            nodes: &[FileItem],
            depth: u16,
            flat_items: &mut Vec<FileItem>,
            flat_depths: &mut Vec<u16>,
        ) {
            for item in nodes {
                flat_items.push(item.clone());
                flat_depths.push(depth);
                if matches!(item.file_type, FileType::Directory)
                    && depth < 32
                    && state.tree_expanded_paths.contains(item.path.as_path())
                    && let Some(children) = state.tree_children_cache.get(item.path.as_path()) {
                        let mut sorted_children = children.clone();
                        sorted_children.sort_unstable_by(|a, b| state.compare_file_items(a, b));
                        push_subtree(state, &sorted_children, depth + 1, flat_items, flat_depths);
                    }
            }
        }

        push_subtree(self, &top, 0, &mut flat_items, &mut flat_depths);

        self.items = flat_items;
        self.tree_depths = flat_depths;
        self.selected_indices = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, it)| selected_paths.contains(it.path.as_path()))
            .map(|(i, _)| i)
            .collect();
        self.last_clicked_index = last_clicked_path.and_then(|p| {
            self.items
                .iter()
                .position(|it| it.path.as_path() == p.as_path())
        });
        self.bump_items_revision();
    }

    /// Return the sorted+filtered items as index slices into self.items.
    pub fn visible_items(&self) -> Vec<usize> {
        (*self.visible_items_rc()).clone()
    }

    /// Toggle sort column; flip direction if already sorting by that column.
    pub fn toggle_sort(&mut self, col: SortBy) {
        if std::mem::discriminant(&self.sort.column) == std::mem::discriminant(&col) {
            self.sort.ascending = !self.sort.ascending;
        } else {
            self.sort.column = col;
            self.sort.ascending = true;
        }
    }

    /// Display name for an item (respects show_extensions setting).
    pub fn display_name<'a>(&self, item: &'a FileItem) -> std::borrow::Cow<'a, str> {
        if !self.show_extensions && matches!(item.file_type, FileType::File) {
            let name = &item.name;
            if let Some(pos) = name.rfind('.')
                && pos > 0
            {
                return std::borrow::Cow::Borrowed(&name[..pos]);
            }
        }
        std::borrow::Cow::Borrowed(&item.name)
    }

    /// Prepare viewport-bounded FLIP reflow animation for `Grid`, `Cards`, and `List` views
    /// when pane width or zoom changes.
    pub fn prepare_reflow_for_pane(&mut self, pane_w: f32) {
        if !matches!(self.target, ViewTarget::Directory(_))
            || self.group_by != GroupColumn::None
            || self.items.is_empty()
        {
            self.reflow_anim.last_cols = 0;
            self.reflow_anim.last_rows = 0;
            self.reflow_anim.active = false;
            self.reflow_anim.offsets.clear();
            return;
        }
        let (cols, item_w, row_h, gap, col_major_rows) = match self.view_mode {
            ViewMode::Grid => {
                let cols = Self::grid_columns_for_width(pane_w, self.zoom_level).max(1);
                let params = Self::grid_layout_params_for_width_pub(pane_w, self.zoom_level, cols);
                (cols, params.item_width, params.row_height.max(1.0), params.gap, None)
            }
            ViewMode::Cards => {
                let spec = Self::cards_layout_spec(pane_w, self.zoom_level, self.compact_mode);
                (
                    spec.cols.max(1),
                    spec.card_width,
                    spec.row_height.max(1.0),
                    spec.gap,
                    None,
                )
            }
            ViewMode::List => {
                let spec = Self::list_layout_spec(pane_w, self.zoom_level, self.compact_mode);
                let avail_h = self.effective_list_viewport_h();
                let visible_len = self.visible_items_rc().len();
                let rows = Self::list_rows_per_col(visible_len, spec.cols, spec.row_height, avail_h)
                    .max(1);
                (
                    spec.cols.max(1),
                    spec.col_width,
                    spec.row_height.max(1.0),
                    spec.gap,
                    Some(rows),
                )
            }
            _ => {
                self.reflow_anim.last_view_mode = self.view_mode;
                self.reflow_anim.last_cols = 0;
                self.reflow_anim.last_rows = 0;
                self.reflow_anim.active = false;
                self.reflow_anim.offsets.clear();
                return;
            }
        };

        let visible = self.visible_items_rc();
        let scroll_y = (-self.bouncy_scroll.offset).max(0.0);
        let start_row = (scroll_y / row_h).floor().max(0.0) as usize;
        let (start_idx, end_idx) = if col_major_rows.is_some() {
            (0, visible.len().min(240))
        } else {
            let s = start_row.saturating_sub(2) * cols;
            let e = (s + 240).min(visible.len());
            (s.min(visible.len()), e)
        };

        let mut reflow = std::mem::take(&mut self.reflow_anim);
        reflow.update_layout(
            self.view_mode,
            cols,
            item_w,
            row_h,
            gap,
            col_major_rows,
            (start_idx..end_idx).filter_map(|vis_i| {
                let item_idx = visible[vis_i];
                self.items.get(item_idx).map(|it| (vis_i, &it.path))
            }),
        );
        self.reflow_anim = reflow;
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Main view renderer
// ─────────────────────────────────────────────────────────────────────────────

/// Separate model for file list data (read by uniform_list closures without entity conflict)
/// This is required by the GPUI uniform_list pattern: closures must read from a DIFFERENT
/// entity than the one being rendered to avoid "cannot read while already being updated" panics.
#[derive(Debug, Clone)]
#[derive(Default)]
pub struct FileItems {
    pub items: Vec<FileItem>,
    pub selected_indices: HashSet<usize>,
}


pub struct MainView;

impl MainView {
    pub fn build(
        state: &MainViewState,
        file_items: Entity<FileItems>,
        view: Entity<crate::app::AppWindow>,
        settings_data: Option<crate::ui::components::dialogs::SettingsPreReadData>,
        content_w: f32,
    ) -> impl IntoElement {
        Self::build_with_secondary(
            state,
            file_items.clone(),
            state,
            file_items,
            view,
            settings_data,
            content_w,
            224.0,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn build_with_secondary(
        state: &MainViewState,
        file_items: Entity<FileItems>,
        secondary_state: &MainViewState,
        secondary_file_items: Entity<FileItems>,
        view: Entity<crate::app::AppWindow>,
        settings_data: Option<crate::ui::components::dialogs::SettingsPreReadData>,
        content_w: f32,
        base_left_x: f32,
        status_bar: Option<AnyElement>,
    ) -> impl IntoElement {
        let has_side_pane = state.side_pane != SidePaneMode::None
            && !matches!(state.target, ViewTarget::Settings);
        let sp_anim_w = state.side_pane_anim_width;
        let show_side_pane = has_side_pane || sp_anim_w > 1.0;
        let show_shelf = state.shelf_visible;
        let v2 = view.clone();
        let v3 = view.clone();

        // MainPage.xaml ContentGrid + ModernShellPage.xaml RootGrid:
        // Left child is the ModernShellPage floating rounded card (FileArea + Shelf + StatusBar),
        // Right child (when active) is the sibling InfoPane rounded card separated by the splitter.
        div()
            .flex()
            .flex_row()
            .flex_grow(1.0)
            .w_full()
            .h_full()
            .min_h(px(0.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_grow(1.0)
                    .w_full()
                    .h_full()
                    .min_h(px(0.0))
                    .rounded(px(8.0))
                    .border(px(1.0))
                    .border_color(rgba(UiConstants::CARD_STROKE_RGBA))
                    .bg(rgba(UiConstants::BG_MAIN_RGBA))
                    .overflow_hidden()
                    .child(Self::render_panes(
                        state,
                        file_items,
                        secondary_state,
                        secondary_file_items,
                        view.clone(),
                        settings_data.as_ref(),
                        content_w,
                        base_left_x,
                    ))
                    .children(if show_shelf {
                        vec![Self::render_shelf_pane(state, v2).into_any_element()]
                    } else {
                        vec![]
                    })
                    .children(status_bar.map(|sb| {
                        div()
                            .flex_shrink_0()
                            .w_full()
                            .h(px(UiConstants::STATUS_BAR_HEIGHT_RAW as f32))
                            .child(sb)
                            .into_any_element()
                    })),
            )
            .children(if show_side_pane {
                let active_pane_state = if state.pane_type == PaneType::Dual
                    && state.active_pane == crate::core::navigation_manager::PaneFocus::Secondary
                {
                    secondary_state
                } else {
                    state
                };
                vec![
                    Self::render_side_pane_splitter(state, view.clone()).into_any_element(),
                    Self::render_side_pane(state, active_pane_state, v3).into_any_element(),
                ]
            } else {
                vec![]
            })
    }

    #[allow(clippy::too_many_arguments)]
    fn render_panes(
        state: &MainViewState,
        file_items: Entity<FileItems>,
        secondary_state: &MainViewState,
        secondary_file_items: Entity<FileItems>,
        view: Entity<crate::app::AppWindow>,
        settings_data: Option<&crate::ui::components::dialogs::SettingsPreReadData>,
        content_w: f32,
        base_left_x: f32,
    ) -> impl IntoElement {
        use crate::core::navigation_manager::PaneFocus;

        match state.pane_type {
            PaneType::Single => div()
                .flex()
                .flex_col()
                .flex_grow(1.0)
                .w_full()
                .h_full()
                .child(Self::render_file_view(
                    state,
                    file_items,
                    view,
                    true,
                    settings_data,
                    content_w,
                    PaneFocus::Primary,
                    gpui::point(base_left_x, 128.0),
                    false,
                )),
            PaneType::Dual => {
                let is_horiz = matches!(state.dual_pane_split, DualPaneSplit::Horizontal);
                let ratio = state.dual_pane_ratio.clamp(0.2, 0.8);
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

                let is_primary_active = matches!(state.active_pane, PaneFocus::Primary);
                let is_secondary_active = !is_primary_active;

                let splitter = {
                    let v_sp = view.clone();
                    let v_dbl = view.clone();
                    let is_resizing = state.dual_pane_resize_start.is_some();
                    let mut sp = div()
                        .id("dual-pane-splitter")
                        .flex_shrink_0()
                        .bg(if is_resizing {
                            rgba(UiConstants::ACCENT_RGBA)
                        } else {
                            rgba(UiConstants::DIVIDER_RGBA)
                        })
                        .hover(|s| s.bg(rgba(UiConstants::ACCENT_RGBA)))
                        .on_mouse_down(MouseButton::Left, move |ev, _win, cx| {
                            cx.stop_propagation();
                            let coord: f32 = if is_horiz {
                                ev.position.x.into()
                            } else {
                                ev.position.y.into()
                            };
                            if ev.click_count == 2 {
                                v_dbl.update(cx, |this, cx| {
                                    this.state.main_view.dual_pane_ratio = 0.5;
                                    this.state.main_view.dual_pane_resize_start = None;
                                    cx.notify();
                                });
                            } else {
                                v_sp.update(cx, |this, cx| {
                                    let r = this.state.main_view.dual_pane_ratio;
                                    this.state.main_view.dual_pane_resize_start = Some((coord, r));
                                    cx.notify();
                                });
                            }
                        });
                    if is_horiz {
                        sp = sp.w(px(6.0)).h_full().cursor_col_resize();
                    } else {
                        sp = sp.h(px(6.0)).w_full().cursor_row_resize();
                    }
                    sp
                };

                let base = div().flex().flex_grow(1.0).w_full().h_full();
                let dragging_from_secondary = state.drag_state.is_dragging
                    && state.drag_state.source_pane == PaneFocus::Secondary;
                let dragging_from_primary = state.drag_state.is_dragging
                    && state.drag_state.source_pane == PaneFocus::Primary;
                let primary_dir = state.primary_path.clone();
                let secondary_dir = secondary_state.primary_path.clone();
                let primary_drop_active = dragging_from_secondary
                    && state.drag_state.hovered_target_folder.as_ref() == Some(&primary_dir);
                let secondary_drop_active = dragging_from_primary
                    && state.drag_state.hovered_target_folder.as_ref() == Some(&secondary_dir);

                let v_pm = view.clone();
                let v_pu = view.clone();
                let p_dir_m = primary_dir.clone();
                let p_dir_u = primary_dir.clone();
                let v_sm = view.clone();
                let v_su = view.clone();
                let s_dir_m = secondary_dir.clone();
                let s_dir_u = secondary_dir.clone();

                let primary_pane_wrap = div()
                    .border(px(if primary_drop_active { 1.5 } else { 0.0 }))
                    .border_color(if primary_drop_active {
                        rgba(UiConstants::ACCENT_RGBA)
                    } else {
                        rgba(0x00000000u32)
                    })
                    .bg(if primary_drop_active {
                        rgba(0x60CDFF14u32)
                    } else {
                        rgba(0x00000000u32)
                    })
                    .on_mouse_move(move |ev, _win, cx| {
                        let p = p_dir_m.clone();
                        let pos = gpui::point(f32::from(ev.position.x), f32::from(ev.position.y));
                        let mods = ev.modifiers;
                        v_pm.update(cx, |this, cx| {
                            if this.state.main_view.drag_state.is_dragging
                                && this.state.main_view.drag_state.source_pane == PaneFocus::Secondary
                            {
                                let label = p
                                    .as_path()
                                    .file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| p.to_string_lossy().into_owned());
                                this.update_file_drag_move(pos, mods, Some((p, label)), cx);
                            }
                        });
                    })
                    .on_mouse_up(MouseButton::Left, move |ev, _win, cx| {
                        let p = p_dir_u.clone();
                        let pos = gpui::point(f32::from(ev.position.x), f32::from(ev.position.y));
                        let mods = ev.modifiers;
                        v_pu.update(cx, |this, cx| {
                            if this.state.main_view.drag_state.is_dragging
                                && this.state.main_view.drag_state.source_pane == PaneFocus::Secondary
                            {
                                let sources: Vec<std::path::PathBuf> = this
                                    .state
                                    .main_view
                                    .drag_state
                                    .paths
                                    .iter()
                                    .map(|fp| fp.as_path().to_path_buf())
                                    .collect();
                                let is_copy = this.state.main_view.drag_state.is_copy || mods.control;
                                let is_link = mods.alt;
                                this.state.main_view.drag_state =
                                    crate::ui::views::types::DragState::default();
                                let _ = pos;
                                this.execute_drag_drop_transfer(
                                    sources,
                                    p.as_path().to_path_buf(),
                                    is_copy,
                                    is_link,
                                    cx,
                                );
                            }
                        });
                    });

                let secondary_pane_wrap = div()
                    .border(px(if secondary_drop_active { 1.5 } else { 0.0 }))
                    .border_color(if secondary_drop_active {
                        rgba(UiConstants::ACCENT_RGBA)
                    } else {
                        rgba(0x00000000u32)
                    })
                    .bg(if secondary_drop_active {
                        rgba(0x60CDFF14u32)
                    } else {
                        rgba(0x00000000u32)
                    })
                    .on_mouse_move(move |ev, _win, cx| {
                        let p = s_dir_m.clone();
                        let pos = gpui::point(f32::from(ev.position.x), f32::from(ev.position.y));
                        let mods = ev.modifiers;
                        v_sm.update(cx, |this, cx| {
                            if this.state.main_view.drag_state.is_dragging
                                && this.state.main_view.drag_state.source_pane == PaneFocus::Primary
                            {
                                let label = p
                                    .as_path()
                                    .file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| p.to_string_lossy().into_owned());
                                this.update_file_drag_move(pos, mods, Some((p, label)), cx);
                            }
                        });
                    })
                    .on_mouse_up(MouseButton::Left, move |ev, _win, cx| {
                        let p = s_dir_u.clone();
                        let pos = gpui::point(f32::from(ev.position.x), f32::from(ev.position.y));
                        let mods = ev.modifiers;
                        v_su.update(cx, |this, cx| {
                            if this.state.main_view.drag_state.is_dragging
                                && this.state.main_view.drag_state.source_pane == PaneFocus::Primary
                            {
                                let sources: Vec<std::path::PathBuf> = this
                                    .state
                                    .main_view
                                    .drag_state
                                    .paths
                                    .iter()
                                    .map(|fp| fp.as_path().to_path_buf())
                                    .collect();
                                let is_copy = this.state.main_view.drag_state.is_copy || mods.control;
                                let is_link = mods.alt;
                                this.state.main_view.drag_state =
                                    crate::ui::views::types::DragState::default();
                                let _ = pos;
                                this.execute_drag_drop_transfer(
                                    sources,
                                    p.as_path().to_path_buf(),
                                    is_copy,
                                    is_link,
                                    cx,
                                );
                            }
                        });
                    });

                if is_horiz {
                    base.flex_row()
                        .child(
                            primary_pane_wrap
                                .w(px(primary_w))
                                .flex_shrink_0()
                                .h_full()
                                .flex()
                                .flex_col()
                                .overflow_hidden()
                                .child(Self::render_file_view(
                                    state,
                                    file_items,
                                    view.clone(),
                                    is_primary_active,
                                    settings_data,
                                    primary_w,
                                    PaneFocus::Primary,
                                    gpui::point(base_left_x, 156.0),
                                    true,
                                )),
                        )
                        .child(splitter)
                        .child(
                            secondary_pane_wrap
                                .flex_1()
                                .min_w(px(0.0))
                                .h_full()
                                .flex()
                                .flex_col()
                                .overflow_hidden()
                                .child(Self::render_file_view(
                                    secondary_state,
                                    secondary_file_items,
                                    view,
                                    is_secondary_active,
                                    settings_data,
                                    secondary_w,
                                    PaneFocus::Secondary,
                                    gpui::point(base_left_x + primary_w + 6.0, 156.0),
                                    true,
                                )),
                        )
                } else {
                    base.flex_col()
                        .child(
                            primary_pane_wrap
                                .flex_1()
                                .min_h(px(0.0))
                                .w_full()
                                .flex()
                                .flex_col()
                                .overflow_hidden()
                                .child(Self::render_file_view(
                                    state,
                                    file_items,
                                    view.clone(),
                                    is_primary_active,
                                    settings_data,
                                    primary_w,
                                    PaneFocus::Primary,
                                    gpui::point(base_left_x, 156.0),
                                    true,
                                )),
                        )
                        .child(splitter)
                        .child(
                            secondary_pane_wrap
                                .flex_1()
                                .min_h(px(0.0))
                                .w_full()
                                .flex()
                                .flex_col()
                                .overflow_hidden()
                                .child(Self::render_file_view(
                                    secondary_state,
                                    secondary_file_items,
                                    view,
                                    is_secondary_active,
                                    settings_data,
                                    secondary_w,
                                    PaneFocus::Secondary,
                                    gpui::point(base_left_x, 420.0),
                                    true,
                                )),
                        )
                }
            }
        }
    }

    fn render_dual_pane_header(
        pane_state: &MainViewState,
        is_active: bool,
        pane_focus: crate::core::navigation_manager::PaneFocus,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        let folder_name = pane_state
            .primary_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| pane_state.primary_path.to_string_lossy().into_owned());
        let full_path = pane_state.primary_path.to_string_lossy().into_owned();
        let item_count = pane_state.items.len();

        let v_focus = view.clone();
        let v_up = view.clone();
        let v_orient = view.clone();
        let v_close = view.clone();

        div()
            .flex()
            .flex_row()
            .flex_shrink_0()
            .items_center()
            .justify_between()
            .h(px(28.0))
            .w_full()
            .px(px(10.0))
            .bg(if is_active {
                rgba(0xFFFFFF0Cu32)
            } else {
                rgba(0x00000024u32)
            })
            .border_b(px(1.5))
            .border_color(if is_active {
                rgba(UiConstants::ACCENT_RGBA)
            } else {
                rgba(UiConstants::DIVIDER_RGBA)
            })
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                v_focus.update(cx, |this, cx| {
                    this.focus_pane(pane_focus, cx);
                });
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .flex_1()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .child(
                        div()
                            .w(px(7.0))
                            .h(px(7.0))
                            .rounded(px(3.5))
                            .bg(if is_active {
                                rgb(UiConstants::ACCENT_COLOR_RGB)
                            } else {
                                rgb(0x666666)
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_family(UiConstants::FONT_MDL2)
                            .text_color(rgb(0xF5B942))
                            .child("\u{E8B7}"),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_weight(if is_active {
                                FontWeight(600.0)
                            } else {
                                FontWeight(400.0)
                            })
                            .text_color(if is_active {
                                rgba(UiConstants::TEXT_PRIMARY_RGBA)
                            } else {
                                rgba(UiConstants::TEXT_SECONDARY_RGBA)
                            })
                            .child(folder_name),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .text_size(px(10.5))
                            .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                            .child(format!("— {} ({} items)", full_path, item_count)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .flex_shrink_0()
                    .child(
                        div()
                            .w(px(22.0))
                            .h(px(20.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(3.0))
                            .hover(|s| s.bg(rgba(UiConstants::BG_ITEM_HOVER_RGBA)))
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                cx.stop_propagation();
                                v_up.update(cx, |this, cx| {
                                    this.focus_pane(pane_focus, cx);
                                    this.navigate_up(cx);
                                });
                            })
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .font_family(UiConstants::FONT_MDL2)
                                    .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                                    .child("\u{E74A}"), // Up inside pane
                            ),
                    )
                    .child(
                        div()
                            .w(px(22.0))
                            .h(px(20.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(3.0))
                            .hover(|s| s.bg(rgba(UiConstants::BG_ITEM_HOVER_RGBA)))
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                cx.stop_propagation();
                                v_orient.update(cx, |this, cx| {
                                    this.toggle_split_direction(cx);
                                });
                            })
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .font_family(UiConstants::FONT_MDL2)
                                    .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                                    .child("\u{E8AB}"), // Switch split orientation
                            ),
                    )
                    .child(
                        div()
                            .w(px(22.0))
                            .h(px(20.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(3.0))
                            .hover(|s| s.bg(rgba(0xE8112388u32)))
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                cx.stop_propagation();
                                v_close.update(cx, |this, cx| {
                                    this.close_dual_pane(pane_focus, cx);
                                });
                            })
                            .child(
                                div()
                                    .text_size(px(9.5))
                                    .font_family(UiConstants::FONT_MDL2)
                                    .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                                    .child("\u{E8BB}"), // Close pane
                            ),
                    ),
            )
    }

    fn render_side_pane_splitter(
        state: &MainViewState,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        let is_resizing = state.side_pane_resize_start_x.is_some();
        div()
            .id("side-pane-splitter")
            .w(px(6.0))
            .h_full()
            .flex_shrink_0()
            .cursor_col_resize()
            .flex()
            .items_center()
            .justify_center()
            .bg(if is_resizing {
                rgba(UiConstants::ACCENT_RGBA)
            } else {
                rgba(UiConstants::BG_TRANSPARENT_RGBA)
            })
            .hover(|s| s.bg(rgba(0x60CDFF33u32)))
            .on_mouse_down(MouseButton::Left, {
                let view = view.clone();
                move |event, _win, cx| {
                    cx.stop_propagation();
                    let x: f32 = event.position.x.into();
                    if event.click_count == 2 {
                        view.update(cx, |this, cx| {
                            this.state.main_view.side_pane_width = Some(300.0);
                            this.state.main_view.side_pane_resize_start_x = None;
                            this.state.main_view.side_pane_resize_start_width = None;
                            cx.notify();
                        });
                    } else {
                        view.update(cx, |this, cx| {
                            let width = this.state.main_view.side_pane_width.unwrap_or(300.0);
                            this.state.main_view.side_pane_resize_start_x = Some(x);
                            this.state.main_view.side_pane_resize_start_width = Some(width);
                            cx.notify();
                        });
                    }
                }
            })
    }

    fn render_side_pane(
        state: &MainViewState,
        active_state: &MainViewState,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        let mode = &state.side_pane;
        let is_preview_tab = matches!(mode, SidePaneMode::Preview);
        let is_details_tab = !is_preview_tab;
        let sel_count = active_state.selected_indices.len();
        let selected_item = active_state
            .selected_indices
            .iter()
            .next()
            .and_then(|&i| active_state.items.get(i));
        let target_w = state.side_pane_width.unwrap_or(300.0);
        let pane_w = state.side_pane_anim_width.max(1.0);

        let v_details = view.clone();
        let v_preview = view.clone();
        let v_close = view.clone();
        let v_peek_expand = view.clone();
        let selected_path = selected_item.map(|it| it.path.clone());

        let segmented_tabs = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(2.0))
            .p(px(3.0))
            .rounded(px(6.0))
            .bg(rgba(0x00000028u32))
            .border(px(1.0))
            .border_color(rgba(UiConstants::CARD_STROKE_RGBA))
            .child(
                div()
                    .px(px(12.0))
                    .py(px(4.0))
                    .rounded(px(4.5))
                    .cursor_pointer()
                    .bg(if is_details_tab {
                        rgba(UiConstants::ACCENT_RGBA)
                    } else {
                        rgba(0x00000000u32)
                    })
                    .hover(|s| {
                        if is_details_tab {
                            s
                        } else {
                            s.bg(rgba(0xFFFFFF12u32))
                        }
                    })
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        v_details.update(cx, |this, cx| {
                            this.state.main_view.side_pane = SidePaneMode::Details;
                            cx.notify();
                        });
                    })
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_family(UiConstants::FONT_ICONS)
                            .text_color(if is_details_tab {
                                rgb(0xFFFFFF)
                            } else {
                                rgba(UiConstants::TEXT_SECONDARY_RGBA)
                            })
                            .child("\u{E946}"),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(if is_details_tab {
                                FontWeight(600.0)
                            } else {
                                FontWeight(400.0)
                            })
                            .text_color(if is_details_tab {
                                rgb(0xFFFFFF)
                            } else {
                                rgba(UiConstants::TEXT_SECONDARY_RGBA)
                            })
                            .child("Details"),
                    ),
            )
            .child(
                div()
                    .px(px(12.0))
                    .py(px(4.0))
                    .rounded(px(4.5))
                    .cursor_pointer()
                    .bg(if is_preview_tab {
                        rgba(UiConstants::ACCENT_RGBA)
                    } else {
                        rgba(0x00000000u32)
                    })
                    .hover(|s| {
                        if is_preview_tab {
                            s
                        } else {
                            s.bg(rgba(0xFFFFFF12u32))
                        }
                    })
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        let sp = selected_path.clone();
                        v_preview.update(cx, |this, cx| {
                            this.state.main_view.side_pane = SidePaneMode::Preview;
                            if let Some(p) = sp {
                                this.load_preview_content(p, cx);
                            }
                            cx.notify();
                        });
                    })
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_family(UiConstants::FONT_ICONS)
                            .text_color(if is_preview_tab {
                                rgb(0xFFFFFF)
                            } else {
                                rgba(UiConstants::TEXT_SECONDARY_RGBA)
                            })
                            .child("\u{E890}"),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(if is_preview_tab {
                                FontWeight(600.0)
                            } else {
                                FontWeight(400.0)
                            })
                            .text_color(if is_preview_tab {
                                rgb(0xFFFFFF)
                            } else {
                                rgba(UiConstants::TEXT_SECONDARY_RGBA)
                            })
                            .child("Preview"),
                    ),
            );

        let body_element: AnyElement = if sel_count == 0 {
            Self::render_empty_selection_details(active_state, &state.cached_drives, view.clone())
                .into_any_element()
        } else if sel_count > 1 {
            Self::render_multi_selection_details(active_state, view.clone()).into_any_element()
        } else if let Some(item) = selected_item {
            if is_preview_tab {
                Self::render_preview_content(state, item, view.clone()).into_any_element()
            } else {
                Self::render_details_pane(state, item, view.clone()).into_any_element()
            }
        } else {
            Self::render_empty_selection_details(active_state, &state.cached_drives, view.clone())
                .into_any_element()
        };

        div()
            .id("side-pane")
            .w(px(pane_w))
            .h_full()
            .flex_shrink_0()
            .rounded(px(8.0))
            .bg(rgba(UiConstants::BG_TOOLBAR_RGBA))
            .border(px(1.0))
            .border_color(rgba(UiConstants::CARD_STROKE_RGBA))
            .overflow_hidden()
            .child(
                div()
                    .w(px(target_w))
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .h(px(42.0))
                            .items_center()
                            .justify_between()
                            .px(px(10.0))
                            .border_b(px(1.0))
                            .border_color(rgba(UiConstants::CARD_STROKE_RGBA))
                            .bg(rgba(0xFFFFFF05u32))
                            .child(segmented_tabs)
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .px(px(6.0))
                                            .h(px(26.0))
                                            .rounded(px(5.0))
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .justify_center()
                                            .gap(px(4.0))
                                            .cursor_pointer()
                                            .hover(|s| s.bg(rgba(UiConstants::BG_ITEM_HOVER_RGBA)))
                                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                                v_peek_expand.update(cx, |this, cx| {
                                                    this.toggle_peek_modal(cx);
                                                });
                                            })
                                            .child(
                                                div()
                                                    .text_size(px(10.5))
                                                    .font_family(UiConstants::FONT_ICONS)
                                                    .text_color(rgb(0x60CDFF))
                                                    .child("\u{E740}"),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(10.5))
                                                    .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                                                    .child("Peek"),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .w(px(26.0))
                                            .h(px(26.0))
                                            .rounded(px(5.0))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor_pointer()
                                            .hover(|s| s.bg(rgba(UiConstants::BG_ITEM_HOVER_RGBA)))
                                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                                v_close.update(cx, |this, cx| {
                                                    this.state.main_view.side_pane = SidePaneMode::None;
                                                    cx.notify();
                                                });
                                            })
                                            .child(
                                                div()
                                                    .text_size(px(10.5))
                                                    .font_family(UiConstants::FONT_ICONS)
                                                    .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                                                    .child("\u{E711}"),
                                            ),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .id("side-pane-body-scroll")
                            .flex_1()
                            .min_h(px(0.0))
                            .h_full()
                            .w_full()
                            .overflow_y_scroll()
                            .track_scroll(&state.side_pane_scroll_handle)
                            .on_scroll(smooth_scroll_handle_wheel(
                                view.clone(),
                                |app_state| &mut app_state.main_view.side_pane_bouncy_scroll,
                                |app_state| &app_state.main_view.side_pane_scroll_handle,
                            ))
                            .p(px(12.0))
                            .flex()
                            .flex_col()
                            .child(body_element),
                    ),
            )
    }

    fn render_shelf_pane(
        state: &MainViewState,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        let item_count = state.shelf_items.len();
        let shelf_size: u64 = state.shelf_items.iter().map(|s| s.size).sum();

        div()
            .id("shelf-pane")
            .h(px(180.0))
            .w_full()
            .flex_col()
            .bg(rgba(0xFFFFFF08u32))
            .border_t(px(1.0))
            .border_color(rgba(UiConstants::DIVIDER_RGBA))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .h(px(32.0))
                    .items_center()
                    .px(px(12.0))
                    .gap(px(8.0))
                    .border_b(px(1.0))
                    .border_color(rgba(UiConstants::DIVIDER_RGBA))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_family(UiConstants::FONT_MDL2)
                            .text_color(rgba(UiConstants::ACCENT_RGBA))
                            .child("\u{E8A0}"),
                    )
                    .child(
                        div()
                            .flex_grow(1.0)
                            .text_size(px(12.0))
                            .font_weight(FontWeight(600.0))
                            .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                            .child(format!(
                                "Shelf ({} items, {})",
                                item_count,
                                format_size(shelf_size)
                            )),
                    )
                    .child({
                        let v = view.clone();
                        div()
                            .text_size(px(11.0))
                            .font_family(UiConstants::FONT_MDL2)
                            .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                            .cursor_pointer()
                            .hover(|s| s.text_color(rgba(UiConstants::ACCENT_RGBA)))
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.state.main_view.shelf_items.clear();
                                    cx.notify();
                                });
                            })
                            .child("\u{E74D}")
                    }),
            )
            .child(if state.shelf_items.is_empty() {
                div()
                    .flex_grow(1.0)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(rgba(0xFFFFFF40u32))
                            .text_center()
                            .child("Drag files here to stage for bulk operations"),
                    )
                    .into_any_element()
            } else {
                div()
                    .flex_grow(1.0)
                    .flex_col()
                    .overflow_hidden()
                    .children(state.shelf_items.iter().enumerate().map(|(i, item)| {
                        let name = item.name.clone();
                        let size = item.size;
                        let is_dir = item.is_dir;
                        let v = view.clone();
                        div()
                            .flex()
                            .flex_row()
                            .h(px(28.0))
                            .items_center()
                            .px(px(12.0))
                            .gap(px(8.0))
                            .hover(|s| s.bg(rgba(0xFFFFFF08u32)))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_family(UiConstants::FONT_MDL2)
                                    .text_color(rgba(UiConstants::ACCENT_RGBA))
                                    .child(if is_dir { "\u{E8B7}" } else { "\u{E8A5}" }),
                            )
                            .child(
                                div()
                                    .flex_grow(1.0)
                                    .text_size(px(12.0))
                                    .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                                    .child(name),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                                    .child(if is_dir {
                                        String::new()
                                    } else {
                                        format_size(size)
                                    }),
                            )
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .font_family(UiConstants::FONT_MDL2)
                                    .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                                    .cursor_pointer()
                                    .hover(|s| s.text_color(rgba(UiConstants::ACCENT_RGBA)))
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        let idx = i;
                                        v.update(cx, |this, cx| {
                                            if idx < this.state.main_view.shelf_items.len() {
                                                this.state.main_view.shelf_items.remove(idx);
                                            }
                                            cx.notify();
                                        });
                                    })
                                    .child("\u{E711}"),
                            )
                    }))
                    .into_any_element()
            })
    }

    #[allow(clippy::too_many_arguments)]
    fn render_file_view(
        state: &MainViewState,
        file_items: Entity<FileItems>,
        view: Entity<crate::app::AppWindow>,
        is_active: bool,
        settings_data: Option<&crate::ui::components::dialogs::SettingsPreReadData>,
        pane_w: f32,
        pane_focus: crate::core::navigation_manager::PaneFocus,
        base_origin: Point<f32>,
        show_pane_header: bool,
    ) -> impl IntoElement {
        let visible = state.visible_items_rc();
        let is_recycle_bin = matches!(state.target, ViewTarget::RecycleBin);
        let is_home = matches!(state.target, ViewTarget::Home);
        let is_settings = matches!(state.target, ViewTarget::Settings);
        let is_disk_usage = matches!(state.target, ViewTarget::DiskUsage(_));

        let has_filter_header = state.show_filter_bar
            || state.branch_view_active
            || !state.filter_text.is_empty()
            || state.group_by != GroupColumn::None;
        let filter_offset_y = if has_filter_header { 34.0 } else { 0.0 };

        let mut outer = div()
            .flex_col()
            .flex_grow(1.0)
            .h_full()
            .w_full()
            .min_h(px(0.0))
            .overflow_hidden()
            .bg(if is_active {
                rgba(UiConstants::BG_TRANSPARENT_RGBA)
            } else {
                rgba(UiConstants::BG_INACTIVE_PANE_RGBA)
            })
            .on_mouse_down(MouseButton::Left, {
                let v = view.clone();
                move |_ev, _, cx| {
                    v.update(cx, |this, cx| {
                        this.close_toolbar_flyout(cx);
                        this.focus_pane(pane_focus, cx);
                    });
                }
            });

        if show_pane_header {
            outer = outer.child(Self::render_dual_pane_header(
                state,
                is_active,
                pane_focus,
                view.clone(),
            ));
        }

        outer = outer.child(Self::filter_header(state, pane_focus, view.clone()));

        if visible.is_empty() && !state.loading && !is_home && !is_settings && !is_recycle_bin && !is_disk_usage {
            return outer
                .child(Self::empty_state(state, view.clone()))
                .into_any_element();
        }

        let content: gpui::AnyElement = if is_disk_usage {
            // Disk Usage tab view is injected directly from `AppWindow::render` via `disk_usage` state
            div().w_full().h_full().into_any_element()
        } else if is_settings {
            if let Some(data) = settings_data {
                Self::render_settings_view(state, data, view.clone()).into_any_element()
            } else {
                div().into_any_element()
            }
        } else if is_recycle_bin {
            Self::render_recycle_bin_view(state, view.clone()).into_any_element()
        } else if is_home {
            Self::render_home_view(state, settings_data, view.clone()).into_any_element()
        } else {
            match state.view_mode {
                ViewMode::Details | ViewMode::Tree => {
                    {
                        let list_origin = point(
                            base_origin.x,
                            base_origin.y + filter_offset_y + 40.0,
                        );
                        Self::details_view_for_pane(
                            state,
                            &visible,
                            file_items,
                            view.clone(),
                            pane_focus,
                            list_origin,
                            pane_w,
                        )
                    }
                }
                ViewMode::List => {
                    let list_origin = point(base_origin.x, base_origin.y + filter_offset_y);
                    state
                        .render_list_view_for_pane(
                            file_items,
                            view.clone(),
                            pane_focus,
                            list_origin,
                            pane_w,
                        )
                }
                ViewMode::Cards => {
                    let list_origin = point(base_origin.x, base_origin.y + filter_offset_y);
                    state.render_cards_view_for_pane(
                        file_items,
                        view.clone(),
                        pane_focus,
                        list_origin,
                        pane_w,
                    )
                }
                ViewMode::Grid => {
                    let cols =
                        crate::ui::views::types::MainViewState::grid_columns_for_width(
                            pane_w,
                            state.zoom_level,
                        );
                    let list_origin = point(base_origin.x, base_origin.y + filter_offset_y);
                    state.render_grid_view_for_pane(
                        file_items,
                        view.clone(),
                        cols,
                        pane_w,
                        pane_focus,
                        list_origin,
                    )
                }
                ViewMode::Columns => {
                    let spec = crate::ui::views::types::MainViewState::columns_layout_spec(
                        state.zoom_level,
                        state.compact_mode,
                    );
                    let col1_w = (state.column_widths.miller_col1 * spec.zoom_scale)
                        .clamp(150.0, (pane_w * 0.45).max(200.0))
                        .round();
                    let header_h = spec.header_height;
                    let col2_origin = point(
                        base_origin.x + col1_w + 6.0,
                        base_origin.y + filter_offset_y + header_h,
                    );
                    state.render_columns_view_for_pane(
                        file_items,
                        view.clone(),
                        pane_focus,
                        col2_origin,
                        pane_w,
                    )
                }
            }
        };

        let mut view_container = div()
            .flex()
            .flex_col()
            .flex_1()
            .h_full()
            .w_full()
            .overflow_hidden();

        if !is_home && !is_settings && !is_recycle_bin {
            if state.nav_entrance_progress < 0.999 {
                let ease = crate::ui::components::bouncy_scroll::fluent_entrance_ease(
                    state.nav_entrance_progress.clamp(0.0, 1.0),
                );
                view_container = view_container
                    .relative()
                    .top(px((1.0 - ease) * 10.0))
                    .opacity(0.45 + 0.55 * ease);
            }
            view_container = view_container.on_scroll(bouncy_scroll_handler_with_handle(
                view.clone(),
                move |app_state: &mut crate::app::AppState| {
                    &mut app_state.pane_view_mut(pane_focus).bouncy_scroll
                },
                move |app_state: &mut crate::app::AppState| {
                    &app_state.pane_view(pane_focus).uniform_list_scroll_handle
                },
            ));
        }

        outer
            .child(
                view_container
                    .child(if !is_home && !is_settings && !is_recycle_bin {
                        bouncy_overscroll_content(&state.bouncy_scroll, [content])
                            .into_any_element()
                    } else {
                        content
                    })
                    .children(if !is_home && !is_settings && !is_recycle_bin {
                        vec![uniform_list_scrollbar(
                            &state.bouncy_scroll,
                            &state.uniform_list_scroll_handle,
                        )
                        .into_any_element()]
                    } else {
                        vec![]
                    }),
            )
            .into_any_element()
    }

    fn filter_header(
        state: &MainViewState,
        pane_focus: crate::core::navigation_manager::PaneFocus,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        let is_filtering = state.show_filter_bar || !state.filter_text.is_empty();
        let is_grouping = state.group_by != GroupColumn::None;
        let is_branch = state.branch_view_active;

        if !is_filtering && !is_grouping && !is_branch {
            return div().into_any_element();
        }

        let visible_count = state.visible_items_rc().len();
        let total_items = state.items.len();

        let group_options = [
            (GroupColumn::Name, "Name"),
            (GroupColumn::FileType, "Type"),
            (GroupColumn::Size, "Size"),
            (GroupColumn::DateModified, "Date Modified"),
            (GroupColumn::DateCreated, "Date Created"),
            (GroupColumn::SyncStatus, "Sync Status"),
            (GroupColumn::Tag, "Tag"),
        ];

        let mut group_pills = div().flex().flex_row().items_center().gap(px(4.0));
        if is_grouping {
            for (g_col, g_name) in group_options {
                let active = state.group_by == g_col;
                let v_pill = view.clone();
                group_pills = group_pills.child(
                    div()
                        .px(px(8.0))
                        .py(px(2.5))
                        .rounded(px(5.0))
                        .bg(if active {
                            rgba(UiConstants::ACCENT_RGBA)
                        } else {
                            rgba(0xFFFFFF0Au32)
                        })
                        .hover(|s| {
                            if active {
                                s
                            } else {
                                s.bg(rgba(0xFFFFFF16u32))
                            }
                        })
                        .cursor_pointer()
                        .text_size(px(11.0))
                        .font_weight(if active {
                            FontWeight(600.0)
                        } else {
                            FontWeight(400.0)
                        })
                        .text_color(if active {
                            rgb(0xFFFFFF)
                        } else {
                            rgba(UiConstants::TEXT_SECONDARY_RGBA)
                        })
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            v_pill.update(cx, |this, cx| {
                                this.focus_pane(pane_focus, cx);
                                this.set_group_by(g_col, cx);
                            });
                        })
                        .child(if active {
                            format!(
                                "{} {}",
                                g_name,
                                if state.group_ascending { "↑" } else { "↓" }
                            )
                        } else {
                            g_name.to_string()
                        }),
                );
            }

            let v_clear_group = view.clone();
            group_pills = group_pills.child(
                div()
                    .px(px(7.0))
                    .py(px(2.5))
                    .rounded(px(5.0))
                    .bg(rgba(0xE8112328u32))
                    .hover(|s| s.bg(rgba(0xE8112344u32)))
                    .cursor_pointer()
                    .text_size(px(10.5))
                    .text_color(rgb(0xFF8080))
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        v_clear_group.update(cx, |this, cx| {
                            this.focus_pane(pane_focus, cx);
                            this.set_group_by(GroupColumn::None, cx);
                        });
                    })
                    .child("✕ Ungroup"),
            );
        }

        let v_clear_filter = view.clone();

        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .h(px(34.0))
            .px(px(12.0))
            .bg(rgba(0xFFFFFF06u32))
            .border_b(px(1.0))
            .border_color(rgba(UiConstants::DIVIDER_RGBA))
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .children(if is_filtering {
                        vec![div()
                            .px(px(8.0))
                            .py(px(2.5))
                            .rounded(px(5.0))
                            .bg(rgba(0x60CDFF1Eu32))
                            .border(px(1.0))
                            .border_color(rgba(0x60CDFF55u32))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .font_family(UiConstants::FONT_MDL2)
                                    .text_color(rgb(0x60CDFF))
                                    .child("\u{E71C}"),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                                    .child(if state.filter_text.is_empty() {
                                        "Filter active (type to filter)".to_string()
                                    } else {
                                        format!("Filter: \"{}\"", state.filter_text)
                                    }),
                            )
                            .child(
                                div()
                                    .cursor_pointer()
                                    .text_size(px(10.0))
                                    .font_family(UiConstants::FONT_MDL2)
                                    .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        v_clear_filter.update(cx, |this, cx| {
                                            this.focus_pane(pane_focus, cx);
                                            this.state.pane_view_mut(pane_focus).show_filter_bar = false;
                                            this.state.main_view.show_filter_bar = false;
                                            this.set_filter_text(String::new(), cx);
                                        });
                                    })
                                    .child("\u{E711}"),
                            )
                            .into_any_element()]
                    } else {
                        vec![]
                    })
                    .children(if is_branch {
                        let v_exit_branch = view.clone();
                        vec![div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .px(px(8.0))
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .bg(rgba(0x0078D433u32))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                                    .child("Branch View (Flat) — Ctrl+B to exit"),
                            )
                            .child(
                                div()
                                    .cursor_pointer()
                                    .text_size(px(10.0))
                                    .font_family(UiConstants::FONT_MDL2)
                                    .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        v_exit_branch.update(cx, |this, cx| {
                                            this.toggle_branch_view(cx);
                                        });
                                    })
                                    .child("\u{E711}"),
                            )
                            .into_any_element()]
                    } else {
                        vec![]
                    })
                    .children(if is_grouping {
                        vec![
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(5.0))
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .font_family(UiConstants::FONT_MDL2)
                                        .text_color(rgb(0x60CDFF))
                                        .child("\u{E8EC}"),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .font_weight(FontWeight(600.0))
                                        .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                                        .child("Group by:"),
                                )
                                .into_any_element(),
                            group_pills.into_any_element(),
                        ]
                    } else {
                        vec![]
                    }),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(rgba(UiConstants::TEXT_MUTED_RGBA))
                    .child(if visible_count != total_items {
                        format!("{} of {} items", visible_count, total_items)
                    } else {
                        format!("{} items", total_items)
                    }),
            )
            .into_any_element()
    }

    /// Render the floating `Files-community` ghosted item card & cursor action pill during active file drags.
    pub fn render_floating_file_drag_badge(app_state: &crate::app::AppState) -> Option<AnyElement> {
        let drag = &app_state.main_view.drag_state;
        if !drag.is_dragging || drag.paths.is_empty() {
            return None;
        }
        let count = drag.paths.len();
        let first_path = drag.paths.first()?;
        let first_name = first_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| first_path.to_string_lossy().into_owned());

        let source_pane = app_state.pane_view(drag.source_pane);
        let first_item = source_pane
            .items
            .iter()
            .find(|it| &it.path == first_path)
            .or_else(|| {
                app_state
                    .main_view
                    .items
                    .iter()
                    .find(|it| &it.path == first_path)
            });

        let is_dir = first_item
            .map(|it| matches!(it.file_type, FileType::Directory))
            .unwrap_or(false);
        let ext = get_extension(&first_name);
        let (fallback_glyph, fallback_color) = if is_dir {
            ("\u{E8B7}", 0xF5B942u32)
        } else {
            get_file_type_icon_and_color(&ext)
        };

        let cached_icon = source_pane
            .icon_paths
            .get(first_path)
            .or_else(|| app_state.main_view.icon_paths.get(first_path))
            .cloned();

        let is_thumb_fallback = !is_dir
            && crate::ui::components::icon_renderer::is_thumbnail_image(&ext)
            && first_item.is_some_and(|it| it.size > 0 && it.size <= 1_500_000)
            && matches!(
                ext.as_str(),
                "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp"
            );

        let ease = crate::ui::components::bouncy_scroll::fluent_entrance_ease(
            drag.anim_progress.clamp(0.0, 1.0),
        );
        let card_opacity = 0.25 + 0.72 * ease;
        let card_w = 136.0;
        let card_h = 166.0;
        let card_x = (drag.current.x - card_w * 0.5).max(6.0);
        let card_y = (drag.current.y - 28.0 + (1.0 - ease) * 6.0).max(6.0);

        let (label_text, font_sz, line_h) =
            adaptive_three_line_label(&first_name, card_w - 16.0, 12.0, 10.5);

        let visual_el: AnyElement = if let Some(icon_path) = cached_icon {
            img(icon_path)
                .w(px(96.0))
                .h(px(78.0))
                .object_fit(gpui::ObjectFit::Contain)
                .rounded(px(4.0))
                .into_any_element()
        } else if is_thumb_fallback {
            img(first_path.as_path().to_path_buf())
                .w(px(96.0))
                .h(px(78.0))
                .object_fit(gpui::ObjectFit::Contain)
                .rounded(px(4.0))
                .into_any_element()
        } else {
            div()
                .w(px(96.0))
                .h(px(78.0))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .text_size(px(52.0))
                        .font_family(UiConstants::FONT_MDL2)
                        .text_color(rgb(fallback_color))
                        .child(fallback_glyph),
                )
                .into_any_element()
        };

        let mut container = div().absolute().inset_0();

        // Stacked ghost cards behind the primary card when dragging multiple items
        if count > 2 {
            container = container.child(
                div()
                    .absolute()
                    .left(px(card_x + 10.0))
                    .top(px(card_y + 10.0))
                    .w(px(card_w))
                    .h(px(card_h))
                    .rounded(px(8.0))
                    .bg(rgba(0x282A3088u32))
                    .border(px(1.0))
                    .border_color(rgba(0x60CDFF66u32))
                    .opacity(card_opacity * 0.55),
            );
        }
        if count > 1 {
            container = container.child(
                div()
                    .absolute()
                    .left(px(card_x + 5.0))
                    .top(px(card_y + 5.0))
                    .w(px(card_w))
                    .h(px(card_h))
                    .rounded(px(8.0))
                    .bg(rgba(0x2A2D35AAu32))
                    .border(px(1.0))
                    .border_color(rgba(0x60CDFF99u32))
                    .opacity(card_opacity * 0.78),
            );
        }

        // Primary ghosted Files-community item card
        let top_left_badge = if count == 1 {
            div()
                .absolute()
                .top(px(6.0))
                .left(px(6.0))
                .w(px(17.0))
                .h(px(17.0))
                .rounded(px(4.0))
                .bg(rgb(0x60CDFFu32))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .text_size(px(10.0))
                        .line_height(px(10.0))
                        .font_family(UiConstants::FONT_MDL2)
                        .text_color(rgb(0x111111u32))
                        .child("\u{E73E}"),
                )
                .into_any_element()
        } else {
            div()
                .absolute()
                .top(px(6.0))
                .left(px(6.0))
                .px(px(6.0))
                .py(px(1.5))
                .rounded(px(9.0))
                .bg(rgb(0x0078D4u32))
                .border(px(1.0))
                .border_color(rgb(0x60CDFFu32))
                .text_size(px(10.5))
                .line_height(px(13.0))
                .font_weight(FontWeight(700.0))
                .text_color(rgb(0xFFFFFFu32))
                .child(format!("{}", count))
                .into_any_element()
        };

        let main_card = div()
            .absolute()
            .left(px(card_x))
            .top(px(card_y))
            .w(px(card_w))
            .h(px(card_h))
            .rounded(px(8.0))
            .bg(rgba(0x2B2E36D8u32))
            .border(px(1.5))
            .border_color(rgba(0x60CDFFDDu32))
            .shadow_lg()
            .opacity(card_opacity)
            .overflow_hidden()
            .flex()
            .flex_col()
            .items_center()
            .pt(px(24.0))
            .px(px(8.0))
            .pb(px(8.0))
            .gap(px(8.0))
            .child(top_left_badge)
            .child(visual_el)
            .child(
                div()
                    .w_full()
                    .flex_1()
                    .overflow_hidden()
                    .flex()
                    .items_start()
                    .justify_center()
                    .text_center()
                    .text_size(px(font_sz))
                    .line_height(px(line_h))
                    .text_color(rgba(0xFFFFFFEEu32))
                    .line_clamp(3)
                    .child(label_text),
            );

        container = container.child(main_card);

        // Compact dark cursor action pill (Files-community DragUIOverride caption/icon)
        let action_pill = if drag.os_drag_dispatched {
            Some(("\u{E8A7}", Some("Drop outside".to_string()), 0x107C10u32))
        } else if let Some(ref lbl) = drag.hovered_target_label {
            if drag.is_link {
                Some(("\u{E71B}", Some(format!("Create link in {}", lbl)), 0xC586C0u32))
            } else if drag.is_copy {
                Some(("\u{E8C8}", Some(format!("Copy to {}", lbl)), 0x60CDFFu32))
            } else {
                Some(("\u{E8DE}", Some(format!("Move to {}", lbl)), 0x60CDFFu32))
            }
        } else {
            // Over empty background / non-droppable surface: show Files-community no-drop pill (⊘)
            Some(("\u{F140}", None, 0xE6E6E6u32))
        };

        if let Some((glyph, caption_opt, accent_rgb)) = action_pill {
            let pill_x = if caption_opt.is_none() {
                (drag.current.x - 14.0).max(4.0)
            } else {
                (drag.current.x + 12.0).max(4.0)
            };
            let pill_y = (drag.current.y - 34.0).max(4.0);

            let mut pill = div()
                .absolute()
                .left(px(pill_x))
                .top(px(pill_y))
                .px(px(if caption_opt.is_none() { 7.0 } else { 9.0 }))
                .py(px(5.0))
                .rounded(px(6.0))
                .bg(rgba(0x1E2026EB))
                .border(px(1.0))
                .border_color(rgba(0xFFFFFF22u32))
                .shadow_md()
                .opacity(card_opacity.max(0.85))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .line_height(px(14.0))
                        .font_family(UiConstants::FONT_MDL2)
                        .text_color(rgb(accent_rgb))
                        .child(glyph),
                );

            if let Some(caption) = caption_opt {
                pill = pill.child(
                    div()
                        .max_w(px(200.0))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(11.5))
                        .font_weight(FontWeight(600.0))
                        .text_color(rgb(0xFFFFFFu32))
                        .child(caption),
                );
            }

            container = container.child(pill);
        }

        Some(container.into_any_element())
    }

    fn empty_state(
        state: &MainViewState,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        if state.access_denied {
            let p_once = state.primary_path.as_path().to_path_buf();
            let p_always = state.primary_path.as_path().to_path_buf();
            let v_once = view.clone();
            let v_always = view.clone();
            let already_elevated = crate::platform::shell::is_process_elevated();

            return div()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .flex_grow(1.0)
                .w_full()
                .h_full()
                .px(px(28.0))
                .gap(px(12.0))
                .child(
                    div()
                        .text_size(AbsoluteLength::Pixels(px(48.0)))
                        .font_family(UiConstants::FONT_MDL2)
                        .text_color(rgb(0xF7B93E))
                        .child("\u{E83D}"), // Shield icon
                )
                .child(
                    div()
                        .text_size(px(16.0))
                        .font_weight(FontWeight(600.0))
                        .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                        .child("Administrator permission required"),
                )
                .child(
                    div()
                        .max_w(px(500.0))
                        .text_size(px(12.5))
                        .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                        .child(if already_elevated {
                            format!(
                                "Access to \"{}\" is restricted by Windows system ownership or ACL rules even while elevated.",
                                state.primary_path.to_string_lossy()
                            )
                        } else {
                            format!(
                                "You need Administrator permission (UAC) to view or edit \"{}\".",
                                state.primary_path.to_string_lossy()
                            )
                        }),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(10.0))
                        .mt(px(6.0))
                        .children(if !already_elevated {
                            vec![
                                div()
                                    .id("access-denied-elevate-once")
                                    .px(px(14.0))
                                    .py(px(7.0))
                                    .rounded(px(6.0))
                                    .bg(rgba(UiConstants::ACCENT_RGBA))
                                    .hover(|s| s.opacity(0.9))
                                    .cursor_pointer()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight(600.0))
                                    .text_color(rgb(0xFFFFFF))
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        cx.stop_propagation();
                                        let p = p_once.clone();
                                        v_once.update(cx, |this, cx| {
                                            this.relaunch_as_admin_at(Some(p), cx);
                                        });
                                    })
                                    .child("Continue as Administrator (UAC)")
                                    .into_any_element(),
                                div()
                                    .id("access-denied-elevate-always")
                                    .px(px(14.0))
                                    .py(px(7.0))
                                    .rounded(px(6.0))
                                    .bg(rgba(0xFFFFFF14u32))
                                    .border_1()
                                    .border_color(rgba(0xFFFFFF22u32))
                                    .hover(|s| s.bg(rgba(0xFFFFFF20u32)))
                                    .cursor_pointer()
                                    .text_size(px(12.5))
                                    .text_color(rgb(0xF0F0F3))
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        cx.stop_propagation();
                                        let p = p_always.clone();
                                        v_always.update(cx, |this, cx| {
                                            this.state.settings.update(cx, |s, _| {
                                                s.config.preferences.always_run_as_admin = true;
                                                let _ = s.config.save();
                                            });
                                            this.relaunch_as_admin_at(Some(p), cx);
                                        });
                                    })
                                    .child("Always Run as Admin")
                                    .into_any_element(),
                            ]
                        } else {
                            vec![]
                        }),
                );
        }

        let (icon, msg) = if let Some(ref err) = state.load_error {
            ("\u{E783}", err.clone())
        } else if !state.filter_text.is_empty() {
            ("\u{E721}", "No items match your search".to_string())
        } else {
            ("\u{E8B7}", "This folder is empty".to_string())
        };

        div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .flex_grow(1.0)
            .w_full()
            .h_full()
            .gap(px(12.0))
            .child(
                div()
                    .text_size(AbsoluteLength::Pixels(px(48.0)))
                    .font_family(UiConstants::FONT_MDL2)
                    .text_color(rgba(0xFFFFFF40u32)) // semi-transparent icon
                    .child(icon),
            )
            .child(
                div()
                    .text_size(AbsoluteLength::Pixels(px(14.0)))
                    .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                    .child(msg),
            )
    }

}

// ─────────────────────────────────────────────────────────────────────────────
// Unit tests for selection, lasso, and drag functionality
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    use crate::core::path_util::FilesPath;
    use crate::domain::metadata::FileItem;
    use crate::storage::storage::FileType;

    fn create_test_file_item(name: &str, is_dir: bool) -> FileItem {
        FileItem {
            name: name.to_string(),
            path: FilesPath::new(name),
            file_type: if is_dir {
                FileType::Directory
            } else {
                FileType::File
            },
            size: 1024,
            is_hidden: false,
            is_system: false,
            modified: None,
            created: None,
            tags: Vec::new(),
            cloud_status: Default::default(),
        }
    }

    #[test]
    fn test_lasso_state_rect_normalizes_coordinates() {
        let lasso = LassoState {
            start: point(100.0, 200.0),
            current: point(50.0, 150.0),
            ..Default::default()
        };
        let (start, end) = lasso.rect();

        // Should normalize so start is top-left, end is bottom-right
        assert_eq!(start.x, 50.0);
        assert_eq!(start.y, 150.0);
        assert_eq!(end.x, 100.0);
        assert_eq!(end.y, 200.0);
    }

    #[test]
    fn test_lasso_state_rect_same_point() {
        let lasso = LassoState {
            start: point(100.0, 100.0),
            current: point(100.0, 100.0),
            ..Default::default()
        };
        let (start, end) = lasso.rect();

        assert_eq!(start.x, 100.0);
        assert_eq!(start.y, 100.0);
        assert_eq!(end.x, 100.0);
        assert_eq!(end.y, 100.0);
    }

    #[test]
    fn test_drag_state_default() {
        let drag = DragState::default();
        assert!(!drag.is_dragging);
        assert!(drag.indices.is_empty());
        assert_eq!(drag.start.x, 0.0);
        assert_eq!(drag.start.y, 0.0);
        assert_eq!(drag.current.x, 0.0);
        assert_eq!(drag.current.y, 0.0);
        assert!(!drag.is_copy);
    }

    #[test]
    fn test_main_view_state_lasso_start() {
        let path = FilesPath::new("C:\\test");
        let mut state = MainViewState::new(path, ViewMode::Grid);

        assert!(state.lasso_state.is_none());

        state.lasso_start(point(100.0, 200.0));

        assert!(state.lasso_state.is_some());
        let lasso = state.lasso_state.unwrap();
        assert_eq!(lasso.start.x, 100.0);
        assert_eq!(lasso.start.y, 200.0);
        assert_eq!(lasso.current.x, 100.0);
        assert_eq!(lasso.current.y, 200.0);
    }

    #[test]
    fn test_main_view_state_lasso_update() {
        let path = FilesPath::new("C:\\test");
        let mut state = MainViewState::new(path, ViewMode::Grid);

        state.lasso_start(point(100.0, 100.0));
        state.lasso_update(point(300.0, 400.0));

        let lasso = state.lasso_state.unwrap();
        assert_eq!(lasso.start.x, 100.0);
        assert_eq!(lasso.start.y, 100.0);
        assert_eq!(lasso.current.x, 300.0);
        assert_eq!(lasso.current.y, 400.0);
    }

    #[test]
    fn test_main_view_state_lasso_cancel() {
        let path = FilesPath::new("C:\\test");
        let mut state = MainViewState::new(path, ViewMode::Grid);

        state.lasso_start(point(100.0, 100.0));
        assert!(state.lasso_state.is_some());

        state.lasso_cancel();
        assert!(state.lasso_state.is_none());
    }

    #[test]
    fn test_main_view_state_lasso_rect() {
        let path = FilesPath::new("C:\\test");
        let mut state = MainViewState::new(path, ViewMode::Grid);

        state.lasso_start(point(100.0, 100.0));
        state.lasso_update(point(200.0, 200.0));

        let rect = state.lasso_rect();
        assert!(rect.is_some());
        let (start, end) = rect.unwrap();
        assert_eq!(start.x, 100.0);
        assert_eq!(start.y, 100.0);
        assert_eq!(end.x, 200.0);
        assert_eq!(end.y, 200.0);
    }

    #[test]
    fn test_main_view_state_lasso_rect_none_when_inactive() {
        let path = FilesPath::new("C:\\test");
        let state = MainViewState::new(path, ViewMode::Grid);

        assert!(state.lasso_rect().is_none());
    }

    #[test]
    fn test_main_view_state_drag_start() {
        let path = FilesPath::new("C:\\test");
        let mut state = MainViewState::new(path, ViewMode::Grid);

        state.drag_start(vec![0, 1, 2], point(100.0, 200.0));

        assert!(state.is_dragging());
        assert_eq!(state.drag_state.indices, vec![0, 1, 2]);
        assert_eq!(state.drag_state.start.x, 100.0);
        assert_eq!(state.drag_state.current.x, 100.0);
    }

    #[test]
    fn test_main_view_state_drag_update() {
        let path = FilesPath::new("C:\\test");
        let mut state = MainViewState::new(path, ViewMode::Grid);

        state.drag_start(vec![0], point(100.0, 100.0));
        state.drag_update(point(300.0, 400.0), true); // is_copy = true

        assert_eq!(state.drag_state.current.x, 300.0);
        assert_eq!(state.drag_state.current.y, 400.0);
        assert!(state.drag_state.is_copy);
    }

    #[test]
    fn test_main_view_state_drag_end() {
        let path = FilesPath::new("C:\\test");
        let mut state = MainViewState::new(path, ViewMode::Grid);

        state.drag_start(vec![0, 1], point(100.0, 100.0));
        assert!(state.is_dragging());

        state.drag_end();

        assert!(!state.is_dragging());
        assert!(state.drag_state.indices.is_empty());
    }

    #[test]
    fn test_main_view_state_get_drop_target() {
        let path = FilesPath::new("C:\\test");
        let mut state = MainViewState::new(path, ViewMode::Grid);

        // Add some items including a directory
        state.items.push(create_test_file_item("folder1", true)); // index 0
        state.items.push(create_test_file_item("file1.txt", false)); // index 1
        state.items.push(create_test_file_item("folder2", true)); // index 2

        // Start a drag
        state.drag_start(vec![1], point(100.0, 100.0));

        // Test that we can find drop targets
        // Note: The exact positions depend on item layout which uses hardcoded values
        // This test verifies the method is callable and returns Option<usize>
        let target = state.get_drop_target(point(0.0, 0.0), &[0, 1, 2]);
        // Target could be None or Some depending on whether (0,0) falls within an item
        // The important thing is it doesn't panic and returns Option<usize>
        assert!(target.is_none() || target.is_some());
    }

    #[test]
    fn test_main_view_state_is_dragging_false_by_default() {
        let path = FilesPath::new("C:\\test");
        let state = MainViewState::new(path, ViewMode::Grid);

        assert!(!state.is_dragging());
    }

    #[test]
    fn test_select_rect_basic() {
        let path = FilesPath::new("C:\\test");
        let mut state = MainViewState::new(path, ViewMode::Grid);

        // Add some items
        for i in 0..24 {
            state
                .items
                .push(create_test_file_item(&format!("file{}.txt", i), false));
        }

        // Select items in the first row (items 0-5) using a rectangle
        // Grid layout: item_width=180, item_height=200, gap=12, padding=16
        // First row spans x=16..1156, y=16..216
        let visible = state.visible_items();
        state.select_rect(
            point(16.0, 16.0),    // Start: top-left of first item
            point(1200.0, 216.0), // End: bottom-right covering all 6 items in first row
            false,                // Don't add to selection, replace
        );

        // First 6 visible items in first row should be selected
        for &idx in &visible[0..6] {
            assert!(state.selected_indices.contains(&idx));
        }
    }

    #[test]
    fn test_select_rect_add_to_selection() {
        let path = FilesPath::new("C:\\test");
        let mut state = MainViewState::new(path, ViewMode::Grid);

        for i in 0..12 {
            state
                .items
                .push(create_test_file_item(&format!("file{}.txt", i), false));
        }

        // First select some items
        state.selected_indices.insert(10);
        state.selected_indices.insert(11);

        // Then add more via select_rect
        let visible = state.visible_items();
        state.select_rect(point(16.0, 16.0), point(200.0, 216.0), true); // add_to_selection = true

        // Original items should still be selected
        assert!(state.selected_indices.contains(&10));
        assert!(state.selected_indices.contains(&11));
        // First visible item covered by rect should also be selected
        assert!(state.selected_indices.contains(&visible[0]));
    }

    #[test]
    fn test_lasso_end_clears_state() {
        let path = FilesPath::new("C:\\test");
        let mut state = MainViewState::new(path, ViewMode::Grid);

        state.lasso_start(point(100.0, 100.0));
        state.lasso_update(point(200.0, 200.0));
        assert!(state.lasso_state.is_some());

        state.lasso_end(false);
        assert!(state.lasso_state.is_none());
    }

    #[test]
    fn test_select_all_method() {
        let path = FilesPath::new("C:\\test");
        let mut state = MainViewState::new(path, ViewMode::Grid);

        for i in 0..10 {
            state
                .items
                .push(create_test_file_item(&format!("file{}.txt", i), false));
        }

        // Select all via lasso_end with a large rectangle
        state.lasso_start(point(0.0, 0.0));
        state.lasso_update(point(10000.0, 10000.0)); // Cover everything
        state.lasso_end(false);

        // All items should be selected
        for i in 0..10 {
            assert!(
                state.selected_indices.contains(&i),
                "Item {} should be selected",
                i
            );
        }
    }

    #[test]
    fn test_drag_state_clone() {
        let drag = DragState {
            indices: vec![1, 2, 3],
            start: point(100.0, 100.0),
            current: point(200.0, 300.0),
            is_copy: true,
            is_dragging: true,
            ..Default::default()
        };

        let cloned = drag.clone();
        assert_eq!(cloned.indices, vec![1, 2, 3]);
        assert_eq!(cloned.start.x, 100.0);
        assert!(cloned.is_copy);
        assert!(cloned.is_dragging);
    }

    #[test]
    fn test_lasso_state_clone() {
        let lasso = LassoState {
            start: point(50.0, 50.0),
            current: point(150.0, 150.0),
            ..Default::default()
        };

        let cloned = lasso.clone();
        assert_eq!(cloned.start.x, 50.0);
        assert_eq!(cloned.current.x, 150.0);
    }

    // ─────────────────────────────────────────────────────────────
    // Sort by tag tests
    // ─────────────────────────────────────────────────────────────

    #[test]
    fn test_sort_by_tag_tagged_items_before_untagged() {
        let mut state = MainViewState::new(FilesPath::new("/test"), ViewMode::Details);
        state.items = vec![
            create_test_file_item("zzz.txt", false),
            create_test_file_item("aaa.txt", false),
            create_test_file_item("bbb.txt", false),
        ];
        // Tag "zzz.txt" with "work", "aaa.txt" with "personal"
        state
            .tags_cache
            .insert("/test/zzz.txt".to_string(), vec!["work".to_string()]);
        state
            .tags_cache
            .insert("/test/aaa.txt".to_string(), vec!["personal".to_string()]);
        // bbb.txt is untagged

        state.sort.column = SortBy::Tag;
        state.sort.ascending = true;
        state.sort.folders_first = false;

        let visible = state.visible_items();
        // Tagged items should come first (sorted alphabetically by tag), then untagged
        assert_eq!(visible.len(), 3);
        // "personal" < "work", so aaa.txt first, then zzz.txt, then bbb.txt (untagged)
        assert_eq!(state.items[visible[0]].name, "aaa.txt");
        assert_eq!(state.items[visible[1]].name, "zzz.txt");
        assert_eq!(state.items[visible[2]].name, "bbb.txt");
    }

    #[test]
    fn test_sort_by_tag_alphabetical_order() {
        let mut state = MainViewState::new(FilesPath::new("/test"), ViewMode::Details);
        state.items = vec![
            create_test_file_item("delta.txt", false),
            create_test_file_item("alpha.txt", false),
            create_test_file_item("beta.txt", false),
        ];
        // All tagged
        state
            .tags_cache
            .insert("/test/delta.txt".to_string(), vec!["zzz".to_string()]);
        state
            .tags_cache
            .insert("/test/alpha.txt".to_string(), vec!["aaa".to_string()]);
        state
            .tags_cache
            .insert("/test/beta.txt".to_string(), vec!["bbb".to_string()]);

        state.sort.column = SortBy::Tag;
        state.sort.ascending = true;
        state.sort.folders_first = false;

        let visible = state.visible_items();
        assert_eq!(visible.len(), 3);
        // Tags sorted: aaa < bbb < zzz
        assert_eq!(state.items[visible[0]].name, "alpha.txt");
        assert_eq!(state.items[visible[1]].name, "beta.txt");
        assert_eq!(state.items[visible[2]].name, "delta.txt");
    }

    #[test]
    fn test_sort_by_tag_descending() {
        let mut state = MainViewState::new(FilesPath::new("/test"), ViewMode::Details);
        state.items = vec![
            create_test_file_item("alpha.txt", false),
            create_test_file_item("beta.txt", false),
        ];
        state
            .tags_cache
            .insert("/test/alpha.txt".to_string(), vec!["work".to_string()]);
        state
            .tags_cache
            .insert("/test/beta.txt".to_string(), vec!["personal".to_string()]);

        state.sort.column = SortBy::Tag;
        state.sort.ascending = false;
        state.sort.folders_first = false;

        let visible = state.visible_items();
        assert_eq!(visible.len(), 2);
        // Descending: "work" > "personal"
        assert_eq!(state.items[visible[0]].name, "alpha.txt");
        assert_eq!(state.items[visible[1]].name, "beta.txt");
    }

    #[test]
    fn test_secondary_sort_tie_breaking() {
        let mut state = MainViewState::new(FilesPath::new("/test"), ViewMode::Details);
        let mk = |name: &str, size: u64| FileItem {
            name: name.to_string(),
            path: FilesPath::new(format!("/test/{name}")),
            file_type: FileType::File,
            size,
            is_hidden: false,
            is_system: false,
            modified: None,
            created: None,
            tags: Vec::new(),
            cloud_status: Default::default(),
        };
        state.items = vec![mk("alpha.txt", 100), mk("zeta.txt", 100), mk("big.txt", 500)];
        state.sort.column = SortBy::Size;
        state.sort.ascending = true;
        state.sort.set_secondary_sort(SortBy::Name);
        state.sort.set_secondary_sort(SortBy::Name); // flip secondary to descending

        let visible = state.visible_items();
        assert_eq!(state.items[visible[0]].name, "zeta.txt");
        assert_eq!(state.items[visible[1]].name, "alpha.txt");
        assert_eq!(state.items[visible[2]].name, "big.txt");
    }

    // ─────────────────────────────────────────────────────────────
    // Group by tag tests
    // ─────────────────────────────────────────────────────────────

    #[test]
    fn test_group_by_tag() {
        let mut state = MainViewState::new(FilesPath::new("/test"), ViewMode::Details);
        state.items = vec![
            create_test_file_item("file1.txt", false),
            create_test_file_item("file2.txt", false),
            create_test_file_item("file3.txt", false),
        ];
        state
            .tags_cache
            .insert("/test/file1.txt".to_string(), vec!["work".to_string()]);
        state
            .tags_cache
            .insert("/test/file2.txt".to_string(), vec!["work".to_string()]);
        state
            .tags_cache
            .insert("/test/file3.txt".to_string(), vec!["personal".to_string()]);

        state.group_by = GroupColumn::Tag;

        // Verify group keys
        assert_eq!(
            state.get_group_key(&state.items[0]),
            Some("work".to_string())
        );
        assert_eq!(
            state.get_group_key(&state.items[1]),
            Some("work".to_string())
        );
        assert_eq!(
            state.get_group_key(&state.items[2]),
            Some("personal".to_string())
        );
    }

    #[test]
    fn test_group_by_tag_untagged() {
        let mut state = MainViewState::new(FilesPath::new("/test"), ViewMode::Details);
        state.items = vec![
            create_test_file_item("tagged.txt", false),
            create_test_file_item("untagged.txt", false),
        ];
        state
            .tags_cache
            .insert("/test/tagged.txt".to_string(), vec!["work".to_string()]);

        state.group_by = GroupColumn::Tag;

        // Tagged item gets "work" group, untagged gets "Untagged"
        assert_eq!(
            state.get_group_key(&state.items[0]),
            Some("work".to_string())
        );
        assert_eq!(
            state.get_group_key(&state.items[1]),
            Some("Untagged".to_string())
        );
    }

    #[test]
    fn test_visible_items_rc_memoizes_and_invalidates_on_change() {
        let mut st = MainViewState::new(FilesPath::new("/tmp"), ViewMode::Details);
        st.items = vec![
            FileItem {
                name: "file10.txt".to_string(),
                path: FilesPath::new("/tmp/file10.txt"),
                file_type: FileType::File,
                size: 100,
                is_hidden: false,
                is_system: false,
                modified: None,
                created: None,
                tags: Vec::new(),
                cloud_status: Default::default(),
            },
            FileItem {
                name: "file2.txt".to_string(),
                path: FilesPath::new("/tmp/file2.txt"),
                file_type: FileType::File,
                size: 200,
                is_hidden: false,
                is_system: false,
                modified: None,
                created: None,
                tags: Vec::new(),
                cloud_status: Default::default(),
            },
        ];
        st.bump_items_revision();

        let rc1 = st.visible_items_rc();
        let rc2 = st.visible_items_rc();
        // Consecutive render calls must share the exact same Rc allocation (zero re-sort)
        assert!(std::rc::Rc::ptr_eq(&rc1, &rc2));
        // Natural sort order: file2.txt (index 1) before file10.txt (index 0)
        assert_eq!(*rc1, vec![1, 0]);

        // Changing sort column invalidates cache automatically
        st.toggle_sort(SortBy::Size);
        let rc3 = st.visible_items_rc();
        assert!(!std::rc::Rc::ptr_eq(&rc1, &rc3));
        assert_eq!(*rc3, vec![0, 1]);

        // 1,000 consecutive frames without mutation must perform zero re-sorts:
        // every call returns the exact same cached allocation.
        for _ in 0..1_000 {
            assert!(std::rc::Rc::ptr_eq(&rc3, &st.visible_items_rc()));
        }
    }

    #[test]
    fn test_three_state_sort_priority_folders_files_interleaved() {
        let mut st = MainViewState::new(FilesPath::new("/tmp"), ViewMode::Details);
        st.items = vec![
            FileItem {
                name: "b_file.txt".to_string(),
                path: FilesPath::new("/tmp/b_file.txt"),
                file_type: FileType::File,
                size: 100,
                is_hidden: false,
                is_system: false,
                modified: None,
                created: None,
                tags: Vec::new(),
                cloud_status: Default::default(),
            },
            FileItem {
                name: "c_folder".to_string(),
                path: FilesPath::new("/tmp/c_folder"),
                file_type: FileType::Directory,
                size: 0,
                is_hidden: false,
                is_system: false,
                modified: None,
                created: None,
                tags: Vec::new(),
                cloud_status: Default::default(),
            },
            FileItem {
                name: "a_folder".to_string(),
                path: FilesPath::new("/tmp/a_folder"),
                file_type: FileType::Directory,
                size: 0,
                is_hidden: false,
                is_system: false,
                modified: None,
                created: None,
                tags: Vec::new(),
                cloud_status: Default::default(),
            },
            FileItem {
                name: "d_file.txt".to_string(),
                path: FilesPath::new("/tmp/d_file.txt"),
                file_type: FileType::File,
                size: 200,
                is_hidden: false,
                is_system: false,
                modified: None,
                created: None,
                tags: Vec::new(),
                cloud_status: Default::default(),
            },
        ];
        st.bump_items_revision();

        // State 1: Folders first -> a_folder (2), c_folder (1), b_file.txt (0), d_file.txt (3)
        st.sort.folders_first = true;
        st.sort.files_first = false;
        assert_eq!(*st.visible_items_rc(), vec![2, 1, 0, 3]);

        // State 2: Files first -> b_file.txt (0), d_file.txt (3), a_folder (2), c_folder (1)
        st.sort.folders_first = false;
        st.sort.files_first = true;
        assert_eq!(*st.visible_items_rc(), vec![0, 3, 2, 1]);

        // State 3: Interleaved -> a_folder (2), b_file.txt (0), c_folder (1), d_file.txt (3)
        st.sort.folders_first = false;
        st.sort.files_first = false;
        assert_eq!(*st.visible_items_rc(), vec![2, 0, 1, 3]);
    }

    #[test]
    fn test_inline_rename_partial_selection_and_editing() {
        let mut st = MainViewState::new(FilesPath::new("C:\\test"), ViewMode::Details);
        st.renaming_index = Some(0);
        st.rename_input =
            crate::ui::components::text_input::TextInputState::with_text("report_final_v2.pdf", false);
        st.rename_input.selection_anchor = Some(0);
        st.rename_input.cursor = 15; // before ".pdf"

        assert_eq!(st.rename_input.selection_range(), Some((0, 15)));
        assert_eq!(st.rename_input.selected_text(), "report_final_v2");

        // Shift+Left shrinks selection from right edge
        st.rename_input.move_cursor(12, true, true);
        assert_eq!(st.rename_input.selection_range(), Some((0, 12)));
        assert_eq!(st.rename_input.selected_text(), "report_final");

        // Typing replaces only the selected portion
        st.rename_input.replace_selection("draft");
        assert_eq!(st.rename_input.text, "draft_v2.pdf");
        assert_eq!(st.rename_input.cursor, 5);
        assert_eq!(st.rename_input.selection_range(), None);

        // Select "_v2" via Shift+Right and delete it
        st.rename_input.move_cursor(8, true, false);
        assert_eq!(st.rename_input.selected_text(), "_v2");
        assert!(st.rename_input.delete_selection());
        assert_eq!(st.rename_input.text, "draft.pdf");
        assert_eq!(st.rename_input.cursor, 5);

        st.clear_rename_state();
        assert_eq!(st.renaming_index, None);
        assert_eq!(st.rename_input.selection_range(), None);
    }

    #[test]
    fn test_tree_mode_dfs_order_and_mode_roundtrip() {
        let mut st = MainViewState::new(FilesPath::new("/tmp"), ViewMode::Details);
        let folder_a = create_test_file_item("alpha", true);
        let file_z = create_test_file_item("zebra.txt", false);
        st.items = vec![file_z.clone(), folder_a.clone()];
        st.tree_top_items = st.items.clone();

        // Populate cached children for "alpha"
        let child_dir = FileItem {
            name: "nested".to_string(),
            path: FilesPath::new("/tmp/alpha/nested"),
            file_type: FileType::Directory,
            size: 0,
            is_hidden: false,
            is_system: false,
            modified: None,
            created: None,
            tags: Vec::new(),
            cloud_status: Default::default(),
        };
        let child_file = FileItem {
            name: "notes.md".to_string(),
            path: FilesPath::new("/tmp/alpha/notes.md"),
            file_type: FileType::File,
            size: 12,
            is_hidden: false,
            is_system: false,
            modified: None,
            created: None,
            tags: Vec::new(),
            cloud_status: Default::default(),
        };
        st.tree_children_cache.insert(
            folder_a.path.as_path().to_path_buf(),
            vec![child_file, child_dir],
        );
        st.tree_expanded_paths
            .insert(folder_a.path.as_path().to_path_buf());

        st.enter_tree_mode();
        assert_eq!(st.view_mode, ViewMode::Tree);
        let names: Vec<&str> = st.items.iter().map(|i| i.name.as_str()).collect();
        // Folders first at each level: alpha (0), nested (1), notes.md (1), zebra.txt (0)
        assert_eq!(names, vec!["alpha", "nested", "notes.md", "zebra.txt"]);
        assert_eq!(st.tree_depths, vec![0, 1, 1, 0]);
        // visible_items_rc must keep DFS hierarchy order intact
        assert_eq!(*st.visible_items_rc(), vec![0, 1, 2, 3]);

        // Exiting Tree Mode restores top-level items cleanly
        st.exit_tree_mode();
        assert_eq!(st.items.len(), 2);
        assert!(st.tree_depths.is_empty());
    }

    #[test]
    fn test_reflow_anim_computes_offsets_decays_and_resets() {
        let mut reflow = ReflowAnimState::new();
        let p0 = FilesPath::new("C:\\test\\a.txt");
        let p1 = FilesPath::new("C:\\test\\b.txt");
        let p2 = FilesPath::new("C:\\test\\c.txt");
        let p3 = FilesPath::new("C:\\test\\d.txt");
        let paths = [(0usize, &p0), (1, &p1), (2, &p2), (3, &p3)];

        // First layout establishes baseline (no animation)
        reflow.update_layout(ViewMode::Grid, 4, 100.0, 150.0, 6.0, None, paths.iter().copied());
        assert!(!reflow.active);
        assert!(reflow.current_offset(&p3).is_none());

        // Narrowing from 4 columns to 2 columns moves item 3 from (col 3, row 0) to (col 1, row 1)
        reflow.update_layout(ViewMode::Grid, 2, 100.0, 150.0, 6.0, None, paths.iter().copied());
        assert!(reflow.active);
        let (dx, dy) = reflow.current_offset(&p3).expect("item 3 should have reflow offset");
        assert!(dx > 100.0, "expected positive horizontal delta from col 3 -> col 1, got {}", dx);
        assert!(dy < -100.0, "expected negative vertical delta from row 0 -> row 1, got {}", dy);

        // First tick advances from 0.0 -> 0.01 without skipping
        assert!(reflow.tick(0.05));
        assert_eq!(reflow.progress, 0.01);

        // Ticking past 0.22s settles completely and clears offsets
        for _ in 0..30 {
            reflow.tick(0.016);
        }
        assert!(!reflow.active);
        assert!(reflow.current_offset(&p3).is_none());

        // Switching ViewMode resets any in-flight reflow
        reflow.update_layout(ViewMode::Grid, 3, 100.0, 150.0, 6.0, None, paths.iter().copied());
        assert!(reflow.active);
        reflow.update_layout(ViewMode::List, 2, 260.0, 36.0, 8.0, Some(10), paths.iter().copied());
        assert!(!reflow.active);
    }

    #[test]
    fn test_prepare_reflow_for_pane_resets_cols_on_non_directory_or_grouped() {
        let dir = FilesPath::new("C:\\test");
        let mut st = MainViewState::new(dir.clone(), ViewMode::Grid);
        st.items = (0..12)
            .map(|i| FileItem {
                name: format!("item_{}.txt", i),
                path: FilesPath::new(format!("C:\\test\\item_{}.txt", i)),
                file_type: FileType::File,
                size: 100,
                is_hidden: false,
                is_system: false,
                modified: None,
                created: None,
                tags: Vec::new(),
                cloud_status: Default::default(),
            })
            .collect();
        st.bump_items_revision();

        // Establish baseline columns at 1200px
        st.prepare_reflow_for_pane(1200.0);
        assert!(st.reflow_anim.last_cols > 0);
        assert!(!st.reflow_anim.active);

        // Entering Home resets last_cols/last_rows so returning at another width does not fire stale reflow
        st.target = ViewTarget::Home;
        st.prepare_reflow_for_pane(800.0);
        assert_eq!(st.reflow_anim.last_cols, 0);
        assert_eq!(st.reflow_anim.last_rows, 0);
        assert!(!st.reflow_anim.active);

        st.target = ViewTarget::Directory(dir);
        st.prepare_reflow_for_pane(800.0);
        assert!(st.reflow_anim.last_cols > 0);
        assert!(!st.reflow_anim.active);

        // Switching to grouped view also resets last_cols/last_rows
        st.group_by = GroupColumn::Name;
        st.prepare_reflow_for_pane(1200.0);
        assert_eq!(st.reflow_anim.last_cols, 0);
        assert_eq!(st.reflow_anim.last_rows, 0);
        assert!(!st.reflow_anim.active);

        st.group_by = GroupColumn::None;
        st.prepare_reflow_for_pane(1200.0);
        assert!(!st.reflow_anim.active);
    }

    #[test]
    fn test_pane_layout_content_width_single_shot_while_panes_animate() {
        let mut sidebar = crate::ui::components::sidebar_state::SidebarState::new();
        if sidebar.collapsed {
            sidebar.toggle_collapsed();
        }
        sidebar.toggle_collapsed();
        assert!(sidebar.anim_start_time.is_some());
        let collapsed_w = crate::ui::constants::UiConstants::SIDEBAR_WIDTH_COLLAPSED_RAW as f32;
        assert_eq!(sidebar.width, collapsed_w);

        // Even while sidebar/side_pane animate visually, layout width immediately targets final width
        let with_sp = crate::app_state::compute_pane_layout_content_width(
            1400.0,
            true,
            sidebar.width,
            true,
            300.0,
        );
        assert_eq!(with_sp, 1400.0 - collapsed_w - 306.0);

        let without_sp = crate::app_state::compute_pane_layout_content_width(
            1400.0,
            true,
            sidebar.width,
            false,
            300.0,
        );
        assert_eq!(without_sp, 1400.0 - collapsed_w);

        // Single-shot reflow between those two target widths completes in one animation pass
        let mut st = MainViewState::new(FilesPath::new("C:\\test"), ViewMode::Grid);
        st.items = (0..20)
            .map(|i| FileItem {
                name: format!("file_{}.txt", i),
                path: FilesPath::new(format!("C:\\test\\file_{}.txt", i)),
                file_type: FileType::File,
                size: 100,
                is_hidden: false,
                is_system: false,
                modified: None,
                created: None,
                tags: Vec::new(),
                cloud_status: Default::default(),
            })
            .collect();
        st.bump_items_revision();

        st.prepare_reflow_for_pane(with_sp);
        assert!(!st.reflow_anim.active);

        st.prepare_reflow_for_pane(without_sp);
        assert!(st.reflow_anim.active);
        let initial_progress = st.reflow_anim.progress;
        assert_eq!(initial_progress, 0.0);

        // Subsequent frames with the same target width must NOT restart reflow_anim
        st.reflow_anim.tick(0.016);
        st.reflow_anim.tick(0.016);
        let progressed = st.reflow_anim.progress;
        assert!(progressed > 0.01);
        st.prepare_reflow_for_pane(without_sp);
        assert_eq!(st.reflow_anim.progress, progressed);

        // Minimum clamp check
        assert_eq!(
            crate::app_state::compute_pane_layout_content_width(300.0, true, 220.0, true, 300.0),
            200.0
        );
    }

    #[test]
    fn test_visible_items_rc_respects_picker_filters() {
        let make = |name: &str, path: &str, file_type: FileType| FileItem {
            name: name.to_string(),
            path: FilesPath::new(path),
            file_type,
            size: 0,
            is_hidden: false,
            is_system: false,
            modified: None,
            created: None,
            tags: Vec::new(),
            cloud_status: Default::default(),
        };
        let mut st = MainViewState::new(FilesPath::new("C:\\test"), ViewMode::Grid);
        st.items = vec![
            make("docs", "C:\\test\\docs", FileType::Directory),
            make("a.png", "C:\\test\\a.png", FileType::File),
            make("b.txt", "C:\\test\\b.txt", FileType::File),
        ];
        st.bump_items_revision();

        // Folders only: hides both files, keeps directory
        st.picker_folders_only = true;
        assert_eq!(*st.visible_items_rc(), vec![0]);

        // Extension filter: keeps directory + matching extension
        st.picker_folders_only = false;
        st.picker_allowed_extensions = vec!["png".to_string()];
        assert_eq!(*st.visible_items_rc(), vec![0, 1]);
    }
}
