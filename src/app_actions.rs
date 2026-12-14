use crate::app_state::{AppWindow, SidebarPinnedDragState, TagState};
use crate::config::config::ViewMode;
use crate::core::path_util::FilesPath;
use crate::ui::components::clipboard_manager::{ClipboardItem, ClipboardState};
use crate::ui::components::dialogs::{DialogType, SettingsTab};
use crate::ui::views::main_view::GroupDragState;
use gpui::*;

use crate::platform::windows::recycle_bin_service::RecycleBinService;

impl AppWindow {
    pub(crate) fn push_toast(
        &mut self,
        message: impl Into<String>,
        severity: crate::ui::components::status_center::ToastSeverity,
        cx: &mut Context<Self>,
    ) {
        let title = match severity {
            crate::ui::components::status_center::ToastSeverity::Success => "Success",
            crate::ui::components::status_center::ToastSeverity::Warning => "Warning",
            crate::ui::components::status_center::ToastSeverity::Error => "Error",
            crate::ui::components::status_center::ToastSeverity::Info => "Notice",
        };
        self.state
            .status_center
            .push_notification(title.to_string(), message.into(), severity, None);
        self.sync_status_center_dialog();
        cx.notify();
    }

    pub fn toggle_group_collapse(&mut self, key: String, cx: &mut Context<Self>) {
        let pane_focus = self.state.active_pane_focus();
        let view = self.state.pane_view_mut(pane_focus);
        if view.collapsed_groups.contains(&key) {
            view.collapsed_groups.remove(&key);
        } else {
            view.collapsed_groups.insert(key);
        }
        cx.notify();
    }

    /// Synchronize `tags_cache` and `item.tags` across both panes from `tag_service`.
    pub fn sync_directory_tags(&mut self, cx: &mut Context<Self>) {
        let all_map = self
            .state
            .tag_service
            .get_all_file_tags_map()
            .unwrap_or_default();
        self.apply_directory_tags_map(all_map, cx);
    }

    /// Apply a pre-fetched `tags_cache` map across active panes without touching SQLite on the UI thread.
    pub fn apply_directory_tags_map(
        &mut self,
        all_map: std::collections::HashMap<String, Vec<String>>,
        cx: &mut Context<Self>,
    ) {
        let is_dual =
            self.state.main_view.pane_type == crate::ui::views::main_view::PaneType::Dual;
        if all_map.is_empty()
            && self.state.main_view.tags_cache.is_empty()
            && (!is_dual || self.state.secondary_view.tags_cache.is_empty())
        {
            return;
        }

        for is_secondary in [false, true] {
            if is_secondary && !is_dual {
                continue;
            }
            let view = if is_secondary {
                &mut self.state.secondary_view
            } else {
                &mut self.state.main_view
            };
            view.tags_cache = all_map.clone();
            for item in &mut view.items {
                if all_map.is_empty() {
                    item.tags.clear();
                } else {
                    let key = item.path.to_string_lossy();
                    item.tags = all_map.get(key.as_ref()).cloned().unwrap_or_default();
                }
            }
            view.bump_items_revision();
        }
        let main_items = self.state.main_view.items.clone();
        self.state.file_items.update(cx, |m, _| {
            m.items = main_items;
        });
        if is_dual {
            let sec_items = self.state.secondary_view.items.clone();
            self.state.secondary_file_items.update(cx, |m, _| {
                m.items = sec_items;
            });
        }
    }

    // === Tag operations ===

    /// Get tags for a file at the given path
    pub fn get_file_tags(&self, path: &FilesPath) -> Vec<String> {
        self.state
            .tag_service
            .get_tags(path.as_path().to_string_lossy().as_ref())
            .unwrap_or_default()
    }

    /// Get tags for currently selected items
    pub fn get_selected_items_tags(&self) -> Vec<(usize, Vec<String>)> {
        let active = self.state.active_view();
        active
            .selected_indices
            .iter()
            .filter_map(|&idx| {
                active.items.get(idx).map(|item| {
                    let tags = self.get_file_tags(&item.path);
                    (idx, tags)
                })
            })
            .collect()
    }

    /// Get all tags with their state across selected items
    pub fn get_common_tags_for_selected(&self) -> Vec<(String, TagState)> {
        let selected_tags = self.get_selected_items_tags();
        let total_selected = selected_tags.len();
        if total_selected == 0 {
            return Vec::new();
        }

        // Collect all unique tags from tag service
        let all_tags = self.state.tag_service.get_all_tags().unwrap_or_default();
        let mut result: Vec<(String, TagState)> = Vec::new();

        for (tag_name, _count) in &all_tags {
            let mut tagged_count = 0;
            for (_idx, tags) in &selected_tags {
                if tags.contains(tag_name) {
                    tagged_count += 1;
                }
            }
            let state = if tagged_count == total_selected {
                TagState::All
            } else if tagged_count > 0 {
                TagState::Some
            } else {
                TagState::None
            };
            result.push((tag_name.clone(), state));
        }

        result
    }

    /// Add a tag to selected items
    pub fn add_tag_to_selected(&mut self, tag: String, cx: &mut Context<Self>) {
        let active_view = self.state.active_view();
        let paths: Vec<FilesPath> = active_view
            .selected_indices
            .iter()
            .filter_map(|&idx| active_view.items.get(idx).map(|it| it.path.clone()))
            .collect();
        for path in paths {
            if let Err(e) = self
                .state
                .tag_service
                .add_tag(path.as_path().to_string_lossy().as_ref(), &tag)
            {
                tracing::error!("Failed to add tag {} to {:?}: {}", tag, path, e);
            }
        }
        self.sync_directory_tags(cx);
        self.refresh_home_tags_cache(cx);
        cx.notify();
    }

    /// Remove a tag from selected items
    pub fn remove_tag_from_selected(&mut self, tag: &str, cx: &mut Context<Self>) {
        let active_view = self.state.active_view();
        let paths: Vec<FilesPath> = active_view
            .selected_indices
            .iter()
            .filter_map(|&idx| active_view.items.get(idx).map(|it| it.path.clone()))
            .collect();
        for path in paths {
            if let Err(e) = self
                .state
                .tag_service
                .remove_tag(path.as_path().to_string_lossy().as_ref(), tag)
            {
                tracing::error!("Failed to remove tag {} from {:?}: {}", tag, path, e);
            }
        }
        self.sync_directory_tags(cx);
        self.refresh_home_tags_cache(cx);
        cx.notify();
    }

    /// Clear all tags from selected items
    pub fn clear_tags_from_selected(&mut self, cx: &mut Context<Self>) {
        let active_view = self.state.active_view();
        let paths: Vec<FilesPath> = active_view
            .selected_indices
            .iter()
            .filter_map(|&idx| active_view.items.get(idx).map(|it| it.path.clone()))
            .collect();
        for path in paths {
            let tags = self.get_file_tags(&path);
            for tag in tags {
                let _ = self
                    .state
                    .tag_service
                    .remove_tag(path.as_path().to_string_lossy().as_ref(), &tag);
            }
        }
        self.sync_directory_tags(cx);
        self.refresh_home_tags_cache(cx);
        cx.notify();
    }

    /// Add a tag to a specific file
    pub fn add_tag_to_file(&mut self, path: &FilesPath, tag: String, cx: &mut Context<Self>) {
        if let Err(e) = self
            .state
            .tag_service
            .add_tag(path.as_path().to_string_lossy().as_ref(), &tag)
        {
            tracing::error!("Failed to add tag {} to {:?}: {}", tag, path, e);
        }
        self.sync_directory_tags(cx);
        self.refresh_home_tags_cache(cx);
        cx.notify();
    }

    /// Get all files with a specific tag
    pub fn get_files_with_tag(&self, tag: &str) -> Vec<String> {
        self.state
            .tag_service
            .get_files_with_tag(tag)
            .unwrap_or_default()
    }

    /// Open all files tagged with the given tag
    /// Each file is opened using the default system handler.
    pub fn open_all_tagged_items(&mut self, tag: String, cx: &mut Context<Self>) {
        let paths = self.get_files_with_tag(&tag);
        let mut dir_to_open: Option<FilesPath> = None;
        let mut files_to_open: Vec<std::path::PathBuf> = Vec::new();
        for path_str in paths {
            let p = std::path::PathBuf::from(&path_str);
            if p.is_dir() {
                if dir_to_open.is_none() {
                    dir_to_open = Some(FilesPath::new(&path_str));
                }
            } else {
                files_to_open.push(p);
            }
        }
        if let Some(dir) = dir_to_open {
            self.navigate(dir, cx);
        }
        if !files_to_open.is_empty() {
            std::thread::spawn(move || {
                #[cfg(windows)]
                let _com = crate::platform::windows::windows_interop::ComGuard::sta();
                for p in files_to_open {
                    if !p.exists() {
                        continue;
                    }
                    #[cfg(windows)]
                    {
                        use std::ffi::OsStr;
                        use std::os::windows::ffi::OsStrExt;
                        use windows::Win32::UI::Shell::ShellExecuteW;
                        use windows::Win32::UI::WindowsAndMessaging::SW_SHOW;

                        let simplified = dunce::simplified(&p);
                        let path_wide: Vec<u16> = OsStr::new(simplified)
                            .encode_wide()
                            .chain(std::iter::once(0))
                            .collect();
                        let dir_wide: Option<Vec<u16>> = simplified.parent().map(|par| {
                            par.as_os_str()
                                .encode_wide()
                                .chain(std::iter::once(0))
                                .collect()
                        });

                        unsafe {
                            ShellExecuteW(
                                None,
                                windows::core::PCWSTR::null(),
                                windows::core::PCWSTR(path_wide.as_ptr()),
                                windows::core::PCWSTR::null(),
                                dir_wide
                                    .as_ref()
                                    .map(|d| windows::core::PCWSTR(d.as_ptr()))
                                    .unwrap_or(windows::core::PCWSTR::null()),
                                SW_SHOW,
                            );
                        }
                    }
                    #[cfg(not(windows))]
                    {
                        use std::process::Command;
                        let _ = Command::new("xdg-open")
                            .arg(&p)
                            .stdin(std::process::Stdio::null())
                            .stdout(std::process::Stdio::null())
                            .stderr(std::process::Stdio::null())
                            .spawn();
                    }
                }
            });
        }
    }

    pub fn cycle_group_by(&mut self, cx: &mut Context<Self>) {
        use crate::config::config::GroupColumn;
        let pane_focus = self.state.active_pane_focus();
        let current = self.state.pane_view(pane_focus).group_by;
        let next = match current {
            GroupColumn::None => GroupColumn::Name,
            GroupColumn::Name => GroupColumn::FileType,
            GroupColumn::FileType => GroupColumn::Size,
            GroupColumn::Size => GroupColumn::DateModified,
            GroupColumn::DateModified => GroupColumn::DateCreated,
            GroupColumn::DateCreated => GroupColumn::SyncStatus,
            GroupColumn::SyncStatus => GroupColumn::Tag,
            GroupColumn::Tag => GroupColumn::None,
        };
        self.set_group_by(next, cx);
    }

    /// Select all items belonging to `group_key` in the active pane (triggered by group header "Select group" pill).
    pub fn select_all_in_group(&mut self, group_key: &str, additive: bool, cx: &mut Context<Self>) {
        let pane_focus = self.state.active_pane_focus();
        {
            let view = self.state.pane_view_mut(pane_focus);
            let visible = view.visible_items_rc();
            if !additive {
                view.selected_indices.clear();
            }
            for &idx in visible.iter() {
                if let Some(item) = view.items.get(idx)
                    && view.get_group_key(item).as_deref() == Some(group_key) {
                        view.selected_indices.insert(idx);
                    }
            }
        }
        self.sync_pane_selection_model(pane_focus, cx);
        cx.notify();
    }

    pub fn pin_folder(&mut self, path: FilesPath, cx: &mut Context<Self>) {
        let settings_entity = self.state.settings.clone();
        let entity_id = settings_entity.entity_id();
        settings_entity.update(cx, |settings, _cx| {
            settings.pin_folder(&path, _cx, entity_id);
        });
        self.state.sidebar.reload(&settings_entity.read(cx).config);
        cx.notify();
    }

    pub fn unpin_folder(&mut self, path: FilesPath, cx: &mut Context<Self>) {
        let settings_entity = self.state.settings.clone();
        let entity_id = settings_entity.entity_id();
        settings_entity.update(cx, |settings, _cx| {
            settings.unpin_folder(&path, _cx, entity_id);
        });
        self.state.sidebar.reload(&settings_entity.read(cx).config);
        cx.notify();
    }

    // ─────────────────────────────────────────────────────────────────────────
    // Group item drag-and-drop reorder
    // ─────────────────────────────────────────────────────────────────────────

    /// Start dragging a grouped item
    pub fn group_drag_start(&mut self, source_index: usize, start_y: f32) {
        self.state.main_view.group_drag_state = GroupDragState {
            dragged_index: Some(source_index),
            source_group_key: None,
            target_group_key: None,
            insert_position: None,
            current_y: start_y,
            is_dragging: true,
        };
    }

    /// Update drag position and calculate drop target
    pub fn group_drag_update(&mut self, current_y: f32) {
        let drag = &mut self.state.main_view.group_drag_state;
        if drag.is_dragging {
            drag.current_y = current_y;
            // Calculate target position based on Y coordinate
            // This would need item heights and group header positions for proper calculation
            // For now, we estimate based on average row height
            let row_height = if self.state.main_view.compact_mode {
                28.0
            } else {
                36.0
            };
            let header_height = if self.state.main_view.compact_mode {
                24.0
            } else {
                32.0
            };
            let base_y = header_height; // Approximate first group header position
            let relative_y = current_y - base_y;

            if relative_y > 0.0 {
                let position = (relative_y / row_height).floor() as usize;
                drag.insert_position = Some(position);
            }
        }
    }

    /// Complete the drag operation and reorder items
    pub fn group_drag_end(&mut self, _cx: &mut Context<Self>) {
        let drag = &self.state.main_view.group_drag_state;
        if drag.is_dragging
            && let (Some(source_idx), Some(target_pos)) = (drag.dragged_index, drag.insert_position)
                && target_pos != source_idx {
                    // Reorder the item within its group
                    self.state
                        .main_view
                        .reorder_item_within_group(source_idx, target_pos);
                }
        self.state.main_view.group_drag_state.is_dragging = false;
        self.state.main_view.group_drag_state.dragged_index = None;
        self.state.main_view.group_drag_state.insert_position = None;
    }

    /// Cancel the drag operation
    pub fn group_drag_cancel(&mut self) {
        self.state.main_view.group_drag_state.is_dragging = false;
        self.state.main_view.group_drag_state.dragged_index = None;
        self.state.main_view.group_drag_state.insert_position = None;
    }

    /// Check if currently dragging a group item
    pub fn is_group_dragging(&self) -> bool {
        self.state.main_view.group_drag_state.is_dragging
    }

    // ─────────────────────────────────────────────────────────────────────────
    // Sidebar pinned item drag-and-drop reorder
    // ─────────────────────────────────────────────────────────────────────────

    /// Start dragging a pinned sidebar item
    pub fn sidebar_drag_start(&mut self, source_index: usize, start_y: f32) {
        self.sidebar_pinned_drag = Some(SidebarPinnedDragState {
            source_index,
            current_y: start_y,
            drop_target_index: None,
            is_dragging: true,
        });
    }

    /// Update drag position and calculate drop target
    pub fn sidebar_drag_update(&mut self, current_y: f32) {
        if let Some(ref mut drag) = self.sidebar_pinned_drag {
            drag.current_y = current_y;
            // Calculate drop target based on Y position
            // This is a simplified calculation - actual implementation would use item heights
            let item_height = 36.0; // UiConstants::ITEM_HEIGHT
            let base_y = 200.0; // Approximate starting Y of pinned items section
            let relative_y = current_y - base_y;
            let target_index = (relative_y / item_height).floor() as usize;
            drag.drop_target_index = Some(target_index);
        }
    }

    /// Complete the drag operation and reorder pinned items
    pub fn sidebar_drag_end(&mut self, cx: &mut Context<Self>) {
        if let Some(drag) = self.sidebar_pinned_drag.take()
            && drag.is_dragging
                && let Some(target_index) = drag.drop_target_index
                    && target_index != drag.source_index {
                        self.reorder_pinned_items(drag.source_index, target_index, cx);
                    }
    }

    /// Cancel the drag operation
    pub fn sidebar_drag_cancel(&mut self) {
        self.sidebar_pinned_drag = None;
    }

    /// Check if currently dragging a pinned item
    pub fn is_sidebar_dragging(&self) -> bool {
        self.sidebar_pinned_drag
            .as_ref()
            .is_some_and(|d| d.is_dragging)
    }

    /// Get the current drop target index during drag
    pub fn get_sidebar_drop_target(&self) -> Option<usize> {
        self.sidebar_pinned_drag
            .as_ref()
            .and_then(|d| d.drop_target_index)
    }

    /// Reorder pinned items: move item at source_index to target_index
    pub(crate) fn reorder_pinned_items(
        &mut self,
        source_index: usize,
        target_index: usize,
        cx: &mut Context<Self>,
    ) {
        let settings_entity = self.state.settings.clone();

        // Get current pinned locations
        let config = settings_entity.read(cx);
        let pinned_locations = config.config().sidebar.pinned_locations.clone();

        if source_index >= pinned_locations.len() || target_index >= pinned_locations.len() {
            return;
        }
        if source_index == target_index {
            return;
        }

        // Reorder: remove from source, insert at destination slot `target_index`.
        let mut new_order = pinned_locations;
        let item = new_order.remove(source_index);
        let insert_idx = target_index.min(new_order.len());
        new_order.insert(insert_idx, item);

        // Save the new order using the update pattern
        settings_entity.update(cx, |settings, _cx| {
            settings.config.sidebar.pinned_locations = new_order.clone();
        });
        let _ = settings_entity.read(cx).config().save();

        // Reload sidebar to reflect changes
        self.state.sidebar.reload(&settings_entity.read(cx).config);
        cx.notify();
    }

    // === Clipboard operations ===

    pub fn cut_selected(&mut self, cx: &mut Context<Self>) {
        let active_view = self.state.active_view();
        let indices: Vec<usize> = active_view
            .selected_indices
            .iter()
            .copied()
            .collect();
        let paths: Vec<FilesPath> = indices
            .iter()
            .filter_map(|&idx| active_view.items.get(idx))
            .map(|item| item.path.clone())
            .collect();
        let items: Vec<ClipboardItem> = paths
            .iter()
            .map(|p| ClipboardItem::new(p.as_path().to_path_buf()))
            .collect();

        if !items.is_empty() {
            let cut_set: std::collections::HashSet<std::path::PathBuf> =
                items.iter().map(|i| i.path.clone()).collect();
            self.state.main_view.cut_paths = cut_set.clone();
            self.state.secondary_view.cut_paths = cut_set;
            self.state.clipboard = ClipboardState::Cut(items.clone());

            // Stage cut files onto the system OS clipboard (CF_HDROP with DROPEFFECT_MOVE + CF_UNICODETEXT)
            let _ = crate::core::clipboard_service::ClipboardService::cut_files(&paths);
            #[cfg(not(windows))]
            {
                let text_paths = paths
                    .iter()
                    .map(|p| p.to_string_lossy().to_string())
                    .collect::<Vec<_>>()
                    .join("\r\n");
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text_paths));
            }

            tracing::info!("Cut {} items to system clipboard", items.len());
        }
        cx.notify();
    }

    pub fn copy_selected(&mut self, cx: &mut Context<Self>) {
        self.state.main_view.cut_paths.clear();
        self.state.secondary_view.cut_paths.clear();
        let active_view = self.state.active_view();
        let indices: Vec<usize> = active_view
            .selected_indices
            .iter()
            .copied()
            .collect();
        let paths: Vec<FilesPath> = indices
            .iter()
            .filter_map(|&idx| active_view.items.get(idx))
            .map(|item| item.path.clone())
            .collect();
        let items: Vec<ClipboardItem> = paths
            .iter()
            .map(|p| ClipboardItem::new(p.as_path().to_path_buf()))
            .collect();

        if !items.is_empty() {
            self.state.clipboard = ClipboardState::Copy(items.clone());

            // Stage copy files onto the system OS clipboard (CF_HDROP with DROPEFFECT_COPY + CF_UNICODETEXT)
            let _ = crate::core::clipboard_service::ClipboardService::copy_files(&paths);
            #[cfg(not(windows))]
            {
                let text_paths = paths
                    .iter()
                    .map(|p| p.to_string_lossy().to_string())
                    .collect::<Vec<_>>()
                    .join("\r\n");
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text_paths));
            }

            tracing::info!("Copied {} items to system clipboard", items.len());
        }
        cx.notify();
    }

    /// Copy all selected items' full paths as text (Files parity:
    /// "Copy item path", Ctrl+Shift+C). Falls back to the current folder.
    pub fn copy_item_path(&mut self, cx: &mut Context<Self>) {
        let active_view = self.state.active_view();
        let mut indices: Vec<usize> = active_view.selected_indices.iter().copied().collect();
        indices.sort_unstable();
        let selected_paths: Vec<String> = indices
            .into_iter()
            .filter_map(|idx| active_view.items.get(idx))
            .map(|item| item.path.as_path().to_string_lossy().to_string())
            .collect();
        let count = selected_paths.len();
        let path_str = if selected_paths.is_empty() {
            active_view
                .primary_path
                .as_path()
                .to_string_lossy()
                .to_string()
        } else {
            #[cfg(windows)]
            let sep = "\r\n";
            #[cfg(not(windows))]
            let sep = "\n";
            selected_paths.join(sep)
        };
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(path_str));
        let msg = if count > 1 {
            format!("Copied {} item paths", count)
        } else {
            "Copied item path".to_string()
        };
        self.push_toast(
            msg,
            crate::ui::components::status_center::ToastSeverity::Info,
            cx,
        );
    }

    /// Create a "New folder" in the current directory and move the current
    /// selection into it (Files "Create folder with selection").
    pub fn create_folder_with_selection(&mut self, cx: &mut Context<Self>) {
        let active = self.state.active_view();
        let dir = active.primary_path.as_path().to_path_buf();
        let mut name = "New folder".to_string();
        let mut i = 2;
        while dir.join(&name).exists() {
            name = format!("New folder ({})", i);
            i += 1;
        }
        let new_dir = dir.join(&name);
        if std::fs::create_dir(&new_dir).is_err() {
            return;
        }
        let selected: Vec<std::path::PathBuf> = active
            .selected_indices
            .iter()
            .filter_map(|&idx| active.items.get(idx))
            .map(|item| item.path.as_path().to_path_buf())
            .collect();
        for src in selected {
            if let Some(file_name) = src.file_name() {
                let _ = std::fs::rename(&src, new_dir.join(file_name));
            }
        }
        self.close_dialog(cx);
        self.refresh(cx);
    }

    /// Create a .lnk shortcut in the current directory for every clipboard
    /// item (Files "Paste shortcut").
    pub fn paste_as_shortcut(&mut self, cx: &mut Context<Self>) {
        use crate::core::shortcut_service::{ShortcutOptions, ShortcutService};
        let dir = self
            .state
            .active_view()
            .primary_path
            .as_path()
            .to_path_buf();
        let mut targets: Vec<std::path::PathBuf> = match &self.state.clipboard {
            crate::ui::components::clipboard_manager::ClipboardState::Cut(items)
            | crate::ui::components::clipboard_manager::ClipboardState::Copy(items) => {
                items.iter().map(|item| item.path.clone()).collect()
            }
            _ => Vec::new(),
        };
        if targets.is_empty()
            && let Some((os_paths, _)) =
                crate::core::clipboard_service::ClipboardService::get_clipboard_files()
        {
            targets = os_paths;
        }
        if targets.is_empty() {
            self.close_dialog(cx);
            return;
        }
        self.close_dialog(cx);
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            for target in targets {
                let stem = target
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "Shortcut".to_string());
                let mut link_name = format!("{} - Shortcut.lnk", stem);
                let mut i = 2;
                while dir.join(&link_name).exists() {
                    link_name = format!("{} - Shortcut ({}).lnk", stem, i);
                    i += 1;
                }
                let target_fp = crate::core::path_util::FilesPath::from(target);
                let link_fp = crate::core::path_util::FilesPath::from(dir.join(&link_name));
                let _ = ShortcutService::create_shortcut(ShortcutOptions::new(target_fp, link_fp));
            }
        });
        cx.foreground_executor()
            .spawn(async move {
                bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    this.refresh(cx);
                });
            })
            .detach();
    }

    pub fn paste(&mut self, cx: &mut Context<Self>) {
        let target_view = self.state.active_view();
        if !matches!(
            target_view.target,
            crate::ui::views::types::ViewTarget::Directory(_)
        ) {
            self.push_toast(
                "Cannot paste into this virtual location".to_string(),
                crate::ui::components::status_center::ToastSeverity::Warning,
                cx,
            );
            return;
        }
        let target_dir = target_view.primary_path.clone();
        self.paste_into(target_dir, cx);
    }

    pub fn paste_into(&mut self, target_dir: FilesPath, cx: &mut Context<Self>) {
        // Query the OS clipboard first (supports items copied from Explorer, browsers, etc.)
        if let Some((os_paths, is_move)) =
            crate::core::clipboard_service::ClipboardService::get_clipboard_files()
            && !os_paths.is_empty()
        {
            let items: Vec<ClipboardItem> = os_paths
                .into_iter()
                .map(ClipboardItem::new)
                .collect();
            self.state.clipboard = if is_move {
                ClipboardState::Cut(items)
            } else {
                ClipboardState::Copy(items)
            };
        }

        if crate::storage::archive_service::ArchiveService::split_archive_path(target_dir.as_path())
            .is_some()
        {
            self.push_toast(
                "Cannot paste directly inside an archive".to_string(),
                crate::ui::components::status_center::ToastSeverity::Warning,
                cx,
            );
            return;
        }
        let target_path = target_dir.as_path().to_path_buf();

        let clipboard_items = match &self.state.clipboard {
            ClipboardState::Cut(items) if !items.is_empty() => items.clone(),
            ClipboardState::Copy(items) if !items.is_empty() => items.clone(),
            _ => {
                tracing::info!("No items to paste");
                return;
            }
        };
        let op_type = match &self.state.clipboard {
            ClipboardState::Cut(_) => "Move",
            ClipboardState::Copy(_) => "Copy",
            _ => return,
        };

        let progress_engine = self.state.progress_engine.clone();
        let this_weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let total = clipboard_items.len();
        let is_cut = matches!(&self.state.clipboard, ClipboardState::Cut(_));

        cx.foreground_executor()
            .spawn(async move {
                use crate::core::progress::OpKind;
                use crate::core::transfer::{
                    TransferOutcome, run_copy_job_recorded_rt, run_move_job_recorded_rt,
                };
                use crate::core::undo_redo::{CopyFilesAction, MoveFilesAction};
                let kind = if is_cut { OpKind::Move } else { OpKind::Copy };
                let job_id = progress_engine
                    .start_job_with_meta(
                        format!("{} ({} items)", op_type, total),
                        kind,
                        Some(crate::core::path_util::FilesPath::from(target_path.clone())),
                        total as u64,
                    )
                    .await;
                let sources: Vec<std::path::PathBuf> = clipboard_items
                    .iter()
                    .map(|item| item.path.as_path().to_path_buf())
                    .collect();
                let invalidation_sources = sources.clone();
                let invalidation_target = target_path.clone();
                let (outcome, recorded_pairs) = if is_cut {
                    run_move_job_recorded_rt(progress_engine.clone(), job_id, sources, target_path)
                        .await
                } else {
                    run_copy_job_recorded_rt(progress_engine.clone(), job_id, sources, target_path)
                        .await
                };
                crate::storage::folder_size::refresh_changed_branch_background(invalidation_target);
                if is_cut {
                    for src in invalidation_sources {
                        if let Some(parent) = src.parent() {
                            crate::storage::folder_size::refresh_changed_branch_background(
                                parent.to_path_buf(),
                            );
                        }
                    }
                }
                match outcome {
                    TransferOutcome::Done => {
                        progress_engine.complete_job(job_id).await;
                    }
                    TransferOutcome::Cancelled => {
                        this_weak
                            .update(&mut async_cx, |this, cx| {
                                this.state.status_center.update_job(
                                    job_id,
                                    crate::core::progress::OperationStatus::Cancelled,
                                );
                                cx.notify();
                            })
                            .ok();
                    }
                    TransferOutcome::Failed(reason) => {
                        progress_engine.fail_job(job_id, reason).await;
                    }
                }

                this_weak
                    .update(&mut async_cx, |this, cx| {
                        if !recorded_pairs.is_empty() {
                            if is_cut {
                                this.state.undo_redo.record_executed(Box::new(MoveFilesAction {
                                    pairs: recorded_pairs,
                                }));
                            } else {
                                this.state.undo_redo.record_executed(Box::new(CopyFilesAction {
                                    pairs: recorded_pairs,
                                }));
                            }
                        }
                        if is_cut {
                            this.state.clipboard = ClipboardState::Empty;
                            this.state.main_view.cut_paths.clear();
                            this.state.secondary_view.cut_paths.clear();
                        }
                        this.refresh(cx);
                        if matches!(
                            this.state.main_view.pane_type,
                            crate::ui::views::main_view::PaneType::Dual
                        ) {
                            this.refresh_secondary_pane(cx);
                        }
                    })
                    .ok();
            })
            .detach();
    }

    // === Preview loading ===

    pub(crate) fn load_preview_content(&mut self, path: FilesPath, cx: &mut Context<Self>) {
        use crate::storage::preview_service;
        use crate::ui::views::main_view::{ImagePreviewInfo, PreviewContent, SvgPreviewInfo};

        // Reset scroll positions and active video playback when switching preview item
        self.state.main_view.side_pane_bouncy_scroll.set_immediate_offset(0.0);
        self.state
            .main_view
            .side_pane_scroll_handle
            .set_offset(gpui::point(px(0.0), px(0.0)));
        self.state.main_view.peek_bouncy_scroll.set_immediate_offset(0.0);
        self.state
            .main_view
            .peek_scroll_handle
            .set_offset(gpui::point(px(0.0), px(0.0)));
        self.state.main_view.video_playing = false;
        self.state.main_view.video_progress = 0.0;
        self.state.main_view.video_frame = None;
        self.state.video_player = None;
        self.state.main_view.office_preview.hide();

        // Determine directory status and cached file size from already-loaded pane items (zero UI-thread I/O).
        let active_focus = self.state.active_pane_focus();
        let matched_item = self
            .state
            .pane_view(active_focus)
            .items
            .iter()
            .chain(self.state.main_view.items.iter())
            .find(|i| i.path == path);
        let is_known_dir = matched_item
            .map(|i| matches!(i.file_type, crate::storage::storage::FileType::Directory))
            .unwrap_or(false);
        let cached_item_size = matched_item.map(|i| i.size).unwrap_or(0);

        // If `path` is a virtual entry inside an archive, handle folder vs single-file preview
        if let Some((arch_path, inner_rel)) =
            crate::storage::archive_service::ArchiveService::split_archive_path(path.as_path())
            && !inner_rel.is_empty()
        {
            if is_known_dir {
                self.state.main_view.preview_content = PreviewContent::None;
                self.state.main_view.preview_text =
                    Some(format!("Folder inside archive: {}", inner_rel));
                cx.notify();
                return;
            }
            self.state.main_view.preview_request_id =
                self.state.main_view.preview_request_id.wrapping_add(1);
            let req_id = self.state.main_view.preview_request_id;
            self.state.main_view.preview_text =
                Some("Extracting entry for preview...".to_string());
            let weak = cx.weak_entity();
            let mut async_cx = cx.to_async();
            let bg = cx.background_executor().spawn(async move {
                crate::storage::archive_service::ArchiveService::extract_single_entry_to_temp(
                    &arch_path,
                    &inner_rel,
                    32 * 1024 * 1024,
                    None,
                )
            });
            cx.foreground_executor()
                .spawn(async move {
                    let res = bg.await;
                    let _ = weak.update(&mut async_cx, |this, cx| {
                        if this.state.main_view.preview_request_id != req_id {
                            return;
                        }
                        match res {
                            Ok(temp_path) => {
                                this.load_preview_content(FilesPath::new(temp_path), cx);
                            }
                            Err(e) => {
                                this.state.main_view.preview_content = PreviewContent::None;
                                this.state.main_view.preview_text =
                                    Some(format!("Cannot preview entry: {}", e));
                                cx.notify();
                            }
                        }
                    });
                })
                .detach();
            return;
        }

        // If `path` is a known directory, load rich folder contents preview!
        if is_known_dir {
            self.load_folder_preview(path, cx);
            return;
        }

        self.state.main_view.preview_request_id =
            self.state.main_view.preview_request_id.wrapping_add(1);
        let req_id = self.state.main_view.preview_request_id;

        let file_name_lower = path
            .as_path()
            .file_name()
            .and_then(|n| n.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();

        // Pure string extension + MIME lookup (zero disk I/O on the UI thread).
        let ext = path
            .as_path()
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        let mime_type = mime_guess::from_path(path.as_path())
            .first_or_octet_stream()
            .essence_str()
            .to_string();
        self.state.main_view.details_cache.mime_type = Some(mime_type);

        // Check special extensionless / filename-keyed files first (Dockerfile, Makefile, CMakeLists.txt, .gitignore, etc.)
        if matches!(
            file_name_lower.as_str(),
            "dockerfile"
                | "makefile"
                | "cmakelists.txt"
                | "justfile"
                | "vagrantfile"
                | "procfile"
                | "gemfile"
                | "rakefile"
        ) {
            self.state.main_view.preview_content = PreviewContent::Code {
                language: file_name_lower,
            };
            self.load_text_preview(path, req_id, true, cx);
            return;
        }

        if crate::storage::archive_service::ArchiveService::is_supported_archive(path.as_path()) {
            self.load_archive_preview(path, req_id, cx);
            return;
        }

        match ext.as_str() {
            // Markdown & Markup Docs
            "md" | "markdown" | "mdx" | "rst" | "adoc" => {
                self.state.main_view.preview_content = PreviewContent::Markdown;
                self.load_text_preview(path, req_id, false, cx);
            }

            // HTML / Web Documents
            "html" | "htm" | "xhtml" => {
                self.state.main_view.preview_content = PreviewContent::Html;
                self.load_text_preview(path, req_id, false, cx);
            }

            // Rich Text Format
            "rtf" => {
                self.state.main_view.preview_content = PreviewContent::RichText;
                self.load_text_preview(path, req_id, false, cx);
            }

            // Tabular Data (CSV / TSV) -> Spreadsheet Table Preview
            "csv" | "tsv" => {
                let delimiter = if ext == "tsv" { '\t' } else { ',' };
                let kind_label = if ext == "tsv" { "TSV" } else { "CSV" }.to_string();
                self.state.main_view.preview_text = Some("Loading table preview...".to_string());
                self.state.main_view.preview_content = PreviewContent::CsvTable {
                    headers: Vec::new(),
                    rows: Vec::new(),
                    total_rows: 0,
                    delimiter,
                    kind: kind_label,
                };
                let mut async_cx = cx.to_async();
                let this_weak = cx.weak_entity();
                let path_clone = path.clone();
                let bg = cx.background_executor().spawn(async move {
                    preview_service::extract_csv_preview(&path_clone, delimiter)
                });
                cx.foreground_executor()
                    .spawn(async move {
                        let res = bg.await;
                        this_weak
                            .update(&mut async_cx, |this, cx| {
                                if this.state.main_view.preview_request_id != req_id {
                                    return;
                                }
                                if let Ok((headers, rows, total_rows)) = res {
                                    this.state.main_view.preview_text = Some(format!(
                                        "{} columns × {} rows",
                                        headers.len(),
                                        total_rows
                                    ));
                                    this.state.main_view.preview_content = PreviewContent::CsvTable {
                                        headers,
                                        rows,
                                        total_rows,
                                        delimiter,
                                        kind: if delimiter == '\t' {
                                            "TSV".to_string()
                                        } else {
                                            "CSV".to_string()
                                        },
                                    };
                                } else {
                                    this.state.main_view.preview_text =
                                        Some("Unable to parse CSV/TSV file.".to_string());
                                }
                                cx.notify();
                            })
                            .ok();
                    })
                    .detach();
            }

            // Vector Graphics (.svg / .svgz) -> resvg + tiny-skia rasterizer + XML source
            "svg" | "svgz" => {
                self.state.main_view.preview_text = Some("Rendering SVG vector preview...".to_string());
                self.state.main_view.preview_content = PreviewContent::Svg(SvgPreviewInfo::default());
                let mut async_cx = cx.to_async();
                let this_weak = cx.weak_entity();
                let path_clone = path.clone();
                let bg = cx.background_executor().spawn(async move {
                    preview_service::extract_svg_preview(&path_clone)
                });
                cx.foreground_executor()
                    .spawn(async move {
                        let res = bg.await;
                        this_weak
                            .update(&mut async_cx, |this, cx| {
                                if this.state.main_view.preview_request_id != req_id {
                                    return;
                                }
                                if let Ok(info) = res {
                                    this.state.main_view.preview_text = Some(info.xml_snippet.clone());
                                    this.state.main_view.preview_content = PreviewContent::Svg(info);
                                } else {
                                    this.state.main_view.preview_text =
                                        Some("Unable to render SVG vector file.".to_string());
                                }
                                cx.notify();
                            })
                            .ok();
                    })
                    .detach();
            }

            // Wide Programming Languages & Configs -> Syntax-Highlighted Code Preview
            "rs" | "py" | "pyw" | "pyi" | "js" | "mjs" | "cjs" | "jsx" | "ts" | "mts" | "cts"
            | "tsx" | "c" | "h" | "cpp" | "cc" | "cxx" | "hpp" | "hxx" | "cs" | "go" | "java"
            | "kt" | "kts" | "swift" | "rb" | "php" | "scala" | "r" | "lua" | "pl" | "pm"
            | "sh" | "bash" | "zsh" | "fish" | "ps1" | "psm1" | "bat" | "cmd" | "sql"
            | "graphql" | "gql" | "proto" | "vue" | "svelte" | "astro" | "dart" | "zig" | "nim"
            | "ex" | "exs" | "erl" | "hs" | "ml" | "mli" | "clj" | "lisp" | "scm" | "vim"
            | "cmake" | "gradle" | "glsl" | "hlsl" | "wgsl" | "css" | "scss" | "sass" | "less"
            | "json" | "jsonc" | "json5" | "jsonl" | "ndjson" | "xml" | "plist" | "xaml"
            | "yaml" | "yml" | "toml" | "ini" | "cfg" | "conf" | "config" | "env"
            | "properties" | "gitignore" | "gitattributes" | "editorconfig" | "npmrc" | "lock"
            | "tex" | "bib" | "nix" | "tf" | "hcl" | "prisma" | "sol" | "asm" | "s" | "diff"
            | "patch" | "reg" | "inf" | "desktop" | "service" | "dockerfile" | "ipynb" => {
                let lang = match ext.as_str() {
                    "rs" => "rust",
                    "py" | "pyw" | "pyi" => "python",
                    "js" | "mjs" | "cjs" | "jsx" => "javascript",
                    "ts" | "mts" | "cts" | "tsx" => "typescript",
                    "c" | "h" => "c",
                    "cpp" | "cc" | "cxx" | "hpp" | "hxx" => "c++",
                    "cs" => "c#",
                    "go" => "go",
                    "java" => "java",
                    "kt" | "kts" => "kotlin",
                    "swift" => "swift",
                    "rb" => "ruby",
                    "php" => "php",
                    "sh" | "bash" | "zsh" | "fish" => "shell",
                    "ps1" | "psm1" => "powershell",
                    "json" | "jsonc" | "json5" | "jsonl" | "ndjson" => "json",
                    "xml" | "plist" | "xaml" => "xml",
                    "yaml" | "yml" => "yaml",
                    "toml" | "ini" | "cfg" | "conf" | "config" | "lock" => "toml",
                    other => other,
                };
                self.state.main_view.preview_content = PreviewContent::Code {
                    language: lang.to_string(),
                };
                self.load_text_preview(path, req_id, true, cx);
            }

            // Plain text & log files
            "txt" | "log" | "out" | "err" | "nfo" | "sub" | "srt" | "vtt" | "lic" | "license" => {
                self.state.main_view.preview_content = PreviewContent::Text(String::new());
                self.load_text_preview(path, req_id, false, cx);
            }

            // Excel workbooks: real cell grid (up to 1000 rows), scrollable both ways
            "xlsx" => {
                self.state.main_view.preview_text = Some("Loading spreadsheet...".to_string());
                self.state.main_view.preview_content = PreviewContent::CsvTable {
                    headers: Vec::new(),
                    rows: Vec::new(),
                    total_rows: 0,
                    delimiter: ',',
                    kind: "XLSX".to_string(),
                };
                let mut async_cx = cx.to_async();
                let this_weak = cx.weak_entity();
                let path_clone = path.clone();
                let bg = cx.background_executor().spawn(async move {
                    preview_service::extract_xlsx_table_preview(&path_clone)
                });
                cx.foreground_executor()
                    .spawn(async move {
                        let res = bg.await;
                        this_weak
                            .update(&mut async_cx, |this, cx| {
                                if this.state.main_view.preview_request_id != req_id {
                                    return;
                                }
                                if let Ok((label, _sheets, headers, rows, total)) = res {
                                    this.state.main_view.preview_text = Some(format!(
                                        "{} columns × {} rows",
                                        headers.len(),
                                        total
                                    ));
                                    this.state.main_view.preview_content = PreviewContent::CsvTable {
                                        headers,
                                        rows,
                                        total_rows: total,
                                        delimiter: ',',
                                        kind: label,
                                    };
                                } else {
                                    this.state.main_view.preview_text =
                                        Some("Unable to read worksheet data.".to_string());
                                }
                                cx.notify();
                            })
                            .ok();
                    })
                    .detach();
            }

            // PowerPoint: real slide images (shapes, images, theme, fonts).
            "pptx" => {
                self.state.main_view.preview_text = Some("Rendering slides...".to_string());
                self.state.main_view.preview_content = PreviewContent::Office {
                    pages: Vec::new(),
                    label: "Slide".to_string(),
                };
                let mut async_cx = cx.to_async();
                let this_weak = cx.weak_entity();
                let path_clone = path.clone();
                let bg = cx.background_executor().spawn(async move {
                    let cache_dir = crate::app_state::icons_cache_dir();
                    let key = crate::app_state::disk_cache_key(&path_clone);
                    preview_service::render_pptx_pages(&path_clone, &cache_dir, &key, 12)
                });
                cx.foreground_executor()
                    .spawn(async move {
                        let res = bg.await;
                        this_weak
                            .update(&mut async_cx, |this, cx| {
                                if this.state.main_view.preview_request_id != req_id {
                                    return;
                                }
                                match res {
                                    Ok(pages) if !pages.is_empty() => {
                                        this.state.main_view.preview_text = None;
                                        this.state.main_view.preview_content =
                                            PreviewContent::Office {
                                                pages,
                                                label: "Slide".to_string(),
                                            };
                                    }
                                    _ => {
                                        this.state.main_view.preview_text = Some(
                                            "Unable to render this presentation.".to_string(),
                                        );
                                        this.state.main_view.preview_content =
                                            PreviewContent::None;
                                    }
                                }
                                cx.notify();
                            })
                            .ok();
                    })
                    .detach();
            }

            // Word / ODF / EPUB: structured Markdown (headings, bold/italic,
            // lists, tables). DOCX goes through the BetterOffice facade first.
            "docx" | "odt" | "epub" => {
                self.state.main_view.preview_text = Some("Loading document preview...".to_string());
                self.state.main_view.preview_content = PreviewContent::Markdown;
                let mut async_cx = cx.to_async();
                let this_weak = cx.weak_entity();
                let path_clone = path.clone();
                let ext_clone = ext.clone();
                let bg = cx.background_executor().spawn(async move {
                    preview_service::extract_office_markdown(&path_clone, &ext_clone)
                });
                cx.foreground_executor()
                    .spawn(async move {
                        let res = bg.await;
                        this_weak
                            .update(&mut async_cx, |this, cx| {
                                if this.state.main_view.preview_request_id != req_id {
                                    return;
                                }
                                match res {
                                    Ok(md) => {
                                        this.state.main_view.preview_text = Some(md);
                                        this.state.main_view.preview_content =
                                            PreviewContent::Markdown;
                                    }
                                    Err(_) => {
                                        this.state.main_view.preview_text = Some(
                                            "Unable to extract document text.".to_string(),
                                        );
                                        this.state.main_view.preview_content =
                                            PreviewContent::Text(String::new());
                                    }
                                }
                                cx.notify();
                            })
                            .ok();
                    })
                    .detach();
            }

            // Office containers without a dedicated handler (.xlsm, .xls, .ods, .odp):
            // visual sheet grid / paginated document preview with rendered page canvas.
            "xlsm" | "xls" | "ods" | "odp" => {
                self.state.main_view.preview_text = None;
                self.state.main_view.preview_content = PreviewContent::OfficeVisual(
                    crate::ui::views::main_view::OfficePreviewInfo::default(),
                );
                let mut async_cx = cx.to_async();
                let this_weak = cx.weak_entity();
                let path_clone = path.clone();
                let ext_clone = ext.clone();
                let bg = cx.background_executor().spawn(async move {
                    preview_service::extract_office_visual_preview(&path_clone, &ext_clone, 0)
                });
                cx.foreground_executor()
                    .spawn(async move {
                        let res = bg.await;
                        this_weak
                            .update(&mut async_cx, |this, cx| {
                                if this.state.main_view.preview_request_id != req_id {
                                    return;
                                }
                                if let Ok(info) = res {
                                    this.state.main_view.preview_content =
                                        PreviewContent::OfficeVisual(info);
                                } else {
                                    this.state.main_view.preview_text =
                                        Some("Unable to render Office document preview.".to_string());
                                }
                                cx.notify();
                            })
                            .ok();
                    })
                    .detach();
            }

            // SQLite Databases (.sqlite, .sqlite3, .db)
            "sqlite" | "sqlite3" | "db" => {
                self.state.main_view.preview_text = Some("Inspecting SQLite schema...".to_string());
                self.state.main_view.preview_content = PreviewContent::Database {
                    tables: Vec::new(),
                    page_size: 4096,
                };
                let mut async_cx = cx.to_async();
                let this_weak = cx.weak_entity();
                let path_clone = path.clone();
                let bg = cx.background_executor().spawn(async move {
                    match preview_service::extract_sqlite_preview(&path_clone) {
                        Ok((tables, page_size)) => Ok(Ok((tables, page_size))),
                        Err(_) => preview_service::extract_binary_hex_preview(&path_clone).map(Err),
                    }
                });
                cx.foreground_executor()
                    .spawn(async move {
                        let res = bg.await;
                        this_weak
                            .update(&mut async_cx, |this, cx| {
                                if this.state.main_view.preview_request_id != req_id {
                                    return;
                                }
                                match res {
                                    Ok(Ok((tables, page_size))) => {
                                        this.state.main_view.preview_text =
                                            Some(format!("{} tables", tables.len()));
                                        this.state.main_view.preview_content =
                                            PreviewContent::Database { tables, page_size };
                                    }
                                    Ok(Err((desc, arch, hex_lines))) => {
                                        this.state.main_view.preview_content =
                                            PreviewContent::BinaryHex {
                                                format_description: desc,
                                                arch,
                                                hex_lines,
                                            };
                                    }
                                    Err(_) => {}
                                }
                                cx.notify();
                            })
                            .ok();
                    })
                    .detach();
            }

            // Typography Fonts (.ttf, .otf, .woff, .woff2)
            "ttf" | "otf" | "woff" | "woff2" => {
                let family_name = path
                    .as_path()
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "Font".to_string());
                self.state.main_view.preview_content = PreviewContent::Font {
                    family_name,
                    format: ext.to_uppercase(),
                    file_size: cached_item_size,
                };
                self.state.main_view.preview_text = None;
                cx.notify();
            }

            // PDF files - progressive background rendering: Stage 1 (Page 1 immediate), Stage 2 (batches of 3)
            "pdf" => {
                self.state.main_view.preview_text = None;
                let mut init_pdf = crate::ui::views::main_view::PdfPreviewInfo::default();
                init_pdf.current_page = 1;
                init_pdf.page_count = 1;
                init_pdf.rendered_page_path = self.state.main_view.icon_paths.get(&path).cloned();
                self.state.main_view.preview_content = PreviewContent::Pdf(init_pdf);

                let mut async_cx = cx.to_async();
                let this_weak = cx.weak_entity();
                let path_clone = path.clone();
                let path_bg = path.clone();
                let bg = cx.background_executor().spawn(async move {
                    let mut info = preview_service::extract_pdf_metadata(&path_bg)?;
                    #[cfg(windows)]
                    {
                        let cache_dir = crate::app_state::icons_cache_dir();
                        let key = crate::app_state::disk_cache_key(&path_bg);
                        if let Ok(pages) = preview_service::render_pdf_page_range(
                            &path_bg,
                            &cache_dir,
                            &key,
                            0,
                            1,
                            720,
                        ) {
                            info.pages = pages;
                        }
                    }
                    Ok::<_, anyhow::Error>(info)
                });
                cx.foreground_executor()
                    .spawn(async move {
                        let res = bg.await;
                        let mut total_pages = 0u32;
                        let mut should_stream = false;
                        this_weak
                            .update(&mut async_cx, |this, cx| {
                                if this.state.main_view.preview_request_id != req_id {
                                    return;
                                }
                                match res {
                                    Ok(mut info) => {
                                        total_pages = info.page_count;
                                        should_stream = total_pages > 1;
                                        if info.rendered_page_path.is_none()
                                            && let Some(first) = info.pages.first().cloned()
                                        {
                                            info.rendered_page_path = Some(first);
                                        }
                                        this.state.main_view.preview_content =
                                            PreviewContent::Pdf(info);
                                        cx.notify();
                                    }
                                    Err(e) => {
                                        this.state.main_view.preview_text = Some(format!(
                                            "PDF Preview\n\nFailed to read PDF metadata: {}",
                                            e
                                        ));
                                        cx.notify();
                                    }
                                }
                            })
                            .ok();

                        #[cfg(windows)]
                        if should_stream {
                            let target_end = total_pages.min(20) as i32;
                            let mut next_start = 1i32;
                            let cache_dir = crate::app_state::icons_cache_dir();
                            let key = crate::app_state::disk_cache_key(&path_clone);
                            while next_start < target_end {
                                let batch_path = path_clone.clone();
                                let batch_dir = cache_dir.clone();
                                let batch_key = key.clone();
                                let s = next_start;
                                let batch_bg = async_cx.background_executor().spawn(async move {
                                    preview_service::render_pdf_page_range(
                                        &batch_path,
                                        &batch_dir,
                                        &batch_key,
                                        s,
                                        3,
                                        720,
                                    )
                                });
                                let Ok(batch_pages) = batch_bg.await else {
                                    break;
                                };
                                if batch_pages.is_empty() {
                                    break;
                                }
                                let mut keep_going = false;
                                let _ = this_weak.update(&mut async_cx, |this, cx| {
                                    if this.state.main_view.preview_request_id != req_id {
                                        return;
                                    }
                                    if let PreviewContent::Pdf(ref mut pdf_info) =
                                        this.state.main_view.preview_content
                                    {
                                        pdf_info.pages.extend(batch_pages);
                                        keep_going = true;
                                        cx.notify();
                                    }
                                });
                                if !keep_going {
                                    break;
                                }
                                next_start += 3;
                            }
                        }
                    })
                    .detach();
            }

            // HEIC/HEIF photos (iPhone): OS WIC codec, shell thumbnail fallback
            "heic" | "heif" => {
                self.load_rasterized_image_preview(path, req_id, "heic", cx);
            }

            // Exotic/proprietary rasters: OS shell thumbnail -> PNG cache
            "avif" | "jxl" | "tga" | "dds" | "raw" | "cr2" | "nef" | "arw" | "psd" | "ai" | "eps" => {
                self.load_rasterized_image_preview(path, req_id, "shell", cx);
            }

            // Raster & Camera Image files -> Bounded <=1024px VRAM-safe preview + EXIF & header metadata
            "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "ico" | "cur" | "tiff" | "tif"
            | "pnm" | "pbm" | "pgm" | "ppm" | "hdr" => {
                let mut init_img = ImagePreviewInfo::default();
                init_img.display_path = self
                    .state
                    .main_view
                    .icon_paths
                    .get(&path)
                    .cloned()
                    .unwrap_or_else(|| path.as_path().to_path_buf());
                init_img.format = ext.to_uppercase();
                self.state.main_view.preview_text = None;
                self.state.main_view.preview_content = PreviewContent::Image(init_img);

                let mut async_cx = cx.to_async();
                let this_weak = cx.weak_entity();
                let path_clone = path.clone();
                let ext_clone = ext.clone();
                let thumb_svc = self.state.thumbnail_service.clone();
                let bg = cx.background_executor().spawn(async move {
                    match preview_service::extract_image_preview(&path_clone, &ext_clone) {
                        Ok(mut info) => {
                            // If dimensions are still 0 (e.g. RAW/HEIC/PSD not decoded by `image` crate),
                            // try OS shell thumbnail fallback (`IShellItemImageFactory` on Windows)
                            if info.width == 0 && info.height == 0
                                && let Some(poster) = thumb_svc.extract_and_save_poster_png(
                                    &path_clone,
                                    crate::platform::windows::thumbnail_service::ThumbnailSize::ExtraLarge,
                                ) {
                                    info.display_path = poster;
                                }
                            Ok(info)
                        }
                        Err(e) => Err(e),
                    }
                });
                cx.foreground_executor()
                    .spawn(async move {
                        let res = bg.await;
                        this_weak
                            .update(&mut async_cx, |this, cx| {
                                if this.state.main_view.preview_request_id != req_id {
                                    return;
                                }
                                if let Ok(info) = res {
                                    this.state.main_view.preview_content =
                                        PreviewContent::Image(info);
                                    cx.notify();
                                }
                            })
                            .ok();
                    })
                    .detach();
            }

            // Audio files - extract metadata & embedded ID3 APIC cover art on background executor
            "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" | "opus" | "wma" | "ape" | "alac"
            | "aiff" => {
                self.state.main_view.preview_text = Some("Loading audio metadata...".to_string());
                self.state.main_view.preview_content =
                    PreviewContent::Audio(crate::ui::views::main_view::MediaPreviewInfo::default());
                let mut async_cx = cx.to_async();
                let this_weak = cx.weak_entity();
                let path_clone = path.clone();
                let ext_clone = ext.clone();
                let bg = cx.background_executor().spawn(async move {
                    preview_service::extract_audio_metadata(&path_clone, &ext_clone)
                });
                cx.foreground_executor()
                    .spawn(async move {
                        let res = bg.await;
                        this_weak
                            .update(&mut async_cx, |this, cx| {
                                if this.state.main_view.preview_request_id != req_id {
                                    return;
                                }
                                if let Ok(info) = res {
                                    let mut content_lines = Vec::new();
                                    if let Some(ref title) = info.title {
                                        content_lines.push(format!("Title: {}", title));
                                    }
                                    if let Some(ref artist) = info.artist {
                                        content_lines.push(format!("Artist: {}", artist));
                                    }
                                    if let Some(ref album) = info.album {
                                        content_lines.push(format!("Album: {}", album));
                                    }
                                    this.state.main_view.preview_text = if content_lines.is_empty() {
                                        None
                                    } else {
                                        Some(content_lines.join("\n"))
                                    };
                                    this.state.main_view.preview_content =
                                        PreviewContent::Audio(info);
                                    cx.notify();
                                }
                            })
                            .ok();
                    })
                    .detach();
            }

            // Video files - native MF playback (+ metadata & poster on background executor)
            "mp4" | "mkv" | "avi" | "mov" | "wmv" | "webm" | "m4v" | "mpg" | "mpeg" | "3gp"
            | "flv" | "vob" | "ogv" | "m2ts" => {
                self.state.main_view.preview_text = Some("Loading video stream...".to_string());
                let cached_poster = self.state.main_view.icon_paths.get(&path).cloned();
                let mut init_info = crate::ui::views::main_view::MediaPreviewInfo::default();
                init_info.poster_path = cached_poster.clone();
                self.state.main_view.preview_content = PreviewContent::Video(init_info);
                // Native playback session (dropped on next selection change).
                {
                    use crate::platform::windows::media_player::{MfPlayer, VideoBackend};
                    let muted = self.state.main_view.video_muted;
                    match VideoBackend::selected() {
                        VideoBackend::MediaFoundation => {
                            match MfPlayer::open(path.as_path().to_path_buf(), None) {
                                Ok(p) => {
                                    p.set_muted(muted);
                                    self.state.video_player = Some(p);
                                }
                                Err(e) => {
                                    tracing::warn!("MF player unavailable: {}", e);
                                    self.state.video_player = None;
                                }
                            }
                        }
                        VideoBackend::Ffmpeg => {
                            // Reserved hook: ffmpeg-sidecar pump plugs in here.
                            tracing::warn!(
                                "FFmpeg backend not bundled yet — timeline simulation active"
                            );
                            self.state.video_player = None;
                        }
                    }
                }

                let mut async_cx = cx.to_async();
                let this_weak = cx.weak_entity();
                let path_clone = path.clone();
                let ext_clone = ext.clone();
                let thumb_svc = self.state.thumbnail_service.clone();
                let bg_path = path_clone.clone();
                let bg = cx.background_executor().spawn(async move {
                    let mut info = preview_service::extract_video_metadata(&bg_path, &ext_clone)
                        .unwrap_or_default();
                    if info.poster_path.is_none() {
                        info.poster_path = cached_poster.or_else(|| {
                            thumb_svc.extract_and_save_poster_png(
                                &bg_path,
                                crate::platform::windows::thumbnail_service::ThumbnailSize::Large,
                            )
                        });
                    }
                    info
                });
                cx.foreground_executor()
                    .spawn(async move {
                        let info = bg.await;
                        this_weak
                            .update(&mut async_cx, |this, cx| {
                                if this.state.main_view.preview_request_id != req_id {
                                    return;
                                }
                                if let Some(ref poster) = info.poster_path {
                                    this.state
                                        .main_view
                                        .icon_paths
                                        .insert(path_clone.clone(), poster.clone());
                                }
                                this.state.main_view.preview_text = info.container_info.clone();
                                this.state.main_view.preview_content = PreviewContent::Video(info);
                                cx.notify();
                            })
                            .ok();
                    })
                    .detach();
            }

            // Archive files - list contents & compression ratio on background executor
            "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "tgz" | "tbz2" | "zst" | "jar"
            | "apk" | "whl" | "nupkg" | "vsix" => {
                self.load_archive_preview(path, req_id, cx);
            }

            // Known Binary / Executable / System files -> PE/ELF/WASM Header + Hex Inspector
            // Windows PE binaries: show the real icon/thumbnail, never hex.
            "exe" | "dll" | "sys" | "msi" | "cpl" | "scr" | "com" | "ocx" => {
                self.load_rasterized_image_preview(path, req_id, "shell", cx);
            }
            "so" | "dylib" | "wasm" | "bin" | "iso" | "img"
            | "class" | "pyc" | "pyd" | "o" | "obj" | "lib" | "a" | "pak" | "dat" => {
                self.load_binary_hex_preview(path, req_id, cx);
            }

            // Shortcut files (.lnk / .url)
            "lnk" | "url" => {
                self.load_text_preview(path, req_id, false, cx);
            }

            // Any other file extension: auto-detect bounded text vs binary Hex Inspector!
            _ => {
                self.load_text_preview(path, req_id, false, cx);
            }
        }
    }

    fn load_binary_hex_preview(&mut self, path: FilesPath, req_id: u64, cx: &mut Context<Self>) {
        use crate::storage::preview_service;
        use crate::ui::views::main_view::PreviewContent;

        self.state.main_view.preview_text = Some("Inspecting binary header...".to_string());
        let mut async_cx = cx.to_async();
        let this_weak = cx.weak_entity();
        let path_clone = path.clone();
        let bg = cx.background_executor().spawn(async move {
            preview_service::extract_binary_hex_preview(&path_clone)
        });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                this_weak
                    .update(&mut async_cx, |this, cx| {
                        if this.state.main_view.preview_request_id != req_id {
                            return;
                        }
                        if let Ok((format_description, arch, hex_lines)) = res {
                            this.state.main_view.preview_text = Some(format_description.clone());
                            this.state.main_view.preview_content = PreviewContent::BinaryHex {
                                format_description,
                                arch,
                                hex_lines,
                            };
                        }
                        cx.notify();
                    })
                    .ok();
            })
            .detach();
    }

    /// Rasterize HEIC/SVG/exotic images to a PNG cache file on the background
    /// executor, then show it via `PreviewContent::Image`.
    fn load_rasterized_image_preview(
        &mut self,
        path: FilesPath,
        req_id: u64,
        kind: &str,
        cx: &mut Context<Self>,
    ) {
        use crate::storage::preview_service;
        use crate::ui::views::main_view::{ImagePreviewInfo, PreviewContent};
        self.state.main_view.preview_text = Some("Rendering image preview...".to_string());
        self.state.main_view.preview_content =
            PreviewContent::Image(ImagePreviewInfo {
                display_path: path.as_path().to_path_buf(),
                ..Default::default()
            });
        let mut async_cx = cx.to_async();
        let this_weak = cx.weak_entity();
        let path_clone = path.clone();
        let kind_owned = kind.to_string();
        let thumb_svc = self.state.thumbnail_service.clone();
        let bg = cx.background_executor().spawn(async move {
            let cache_dir = crate::app_state::icons_cache_dir();
            let out_path = cache_dir.join(format!(
                "{}_{}.png",
                crate::app_state::disk_cache_key(&path_clone),
                kind_owned
            ));
            if out_path.exists() {
                return Some(out_path);
            }
            let rasterized = if kind_owned == "heic" {
                #[cfg(windows)]
                {
                    preview_service::decode_heic_wic_preview(&path_clone, &out_path).is_ok()
                }
                #[cfg(not(windows))]
                {
                    false
                }
            } else {
                false
            };
            if rasterized || out_path.exists() {
                return Some(out_path);
            }
            // Universal fallback: OS shell thumbnail -> PNG cache.
            if let Ok(res) = thumb_svc.extract_thumbnail(
                &path_clone,
                crate::platform::windows::thumbnail_service::ThumbnailSize::Large,
            )
                && !res.data.is_empty()
                    && preview_service::save_bgra_png(&res.data, res.width, res.height, &out_path)
                {
                    return Some(out_path);
                }
            None
        });
        cx.foreground_executor()
            .spawn(async move {
                let png = bg.await;
                this_weak
                    .update(&mut async_cx, |this, cx| {
                        if this.state.main_view.preview_request_id != req_id {
                            return;
                        }
                        this.state.main_view.preview_text = None;
                        this.state.main_view.preview_content = match png {
                            Some(cached) => PreviewContent::Image(ImagePreviewInfo {
                                display_path: cached,
                                ..Default::default()
                            }),
                            // Total failure: generic file card instead of a blank canvas.
                            None => PreviewContent::None,
                        };
                        cx.notify();
                    })
                    .ok();
            })
            .detach();
    }

    fn load_text_preview(
        &mut self,
        path: FilesPath,
        req_id: u64,
        prehighlight_code: bool,
        cx: &mut Context<Self>,
    ) {
        use crate::storage::preview_service;
        use crate::ui::views::main_view::{MainView, PreviewContent};

        self.state.main_view.preview_text = Some("Loading preview...".to_string());

        let mut async_cx = cx.to_async();
        let this_weak = cx.weak_entity();
        let path_clone = path.clone();
        let bg = cx.background_executor().spawn(async move {
            let loaded = preview_service::read_bounded_text_or_detect_binary(&path_clone)?;
            match loaded {
                Ok(text) => {
                    let highlighted = if prehighlight_code {
                        // Cap syntax highlighting to first 300 lines & max 200 chars/line for instant 120 FPS rendering
                        let capped: String = text
                            .lines()
                            .take(300)
                            .map(|l| {
                                if l.len() > 200 {
                                    let cut = l.char_indices().nth(200).map(|(i, _)| i).unwrap_or(l.len());
                                    format!("{} …", &l[..cut])
                                } else {
                                    l.to_string()
                                }
                            })
                            .collect::<Vec<_>>()
                            .join("\n");
                        std::sync::Arc::new(MainView::highlight_code(&capped))
                    } else {
                        std::sync::Arc::new(Vec::new())
                    };
                    Ok::<_, anyhow::Error>(Ok((text, highlighted)))
                }
                Err(binary_sample) => {
                    let (desc, arch) = preview_service::extract_binary_hex_preview(&path_clone)
                        .map(|(d, a, _)| (d, a))
                        .unwrap_or_else(|_| ("Binary File".to_string(), None));
                    let hex_lines = preview_service::format_hex_lines(&binary_sample);
                    Ok(Err((desc, arch, hex_lines)))
                }
            }
        });

        cx.foreground_executor()
            .spawn(async move {
                let result = bg.await;
                this_weak
                    .update(&mut async_cx, |this, cx| {
                        if this.state.main_view.preview_request_id != req_id {
                            return;
                        }
                        match result {
                            Ok(Ok((text, highlighted))) => {
                                this.state.main_view.preview_highlighted_lines = highlighted;
                                this.state.main_view.preview_text = Some(text);
                            }
                            Ok(Err((format_description, arch, hex_lines))) => {
                                this.state.main_view.preview_text =
                                    Some(format_description.clone());
                                this.state.main_view.preview_content = PreviewContent::BinaryHex {
                                    format_description,
                                    arch,
                                    hex_lines,
                                };
                            }
                            Err(_) => {
                                this.state.main_view.preview_text =
                                    Some("Unable to load file preview.".to_string());
                            }
                        }
                        cx.notify();
                    })
                    .ok();
            })
            .detach();
    }

    fn load_archive_preview(&mut self, path: FilesPath, req_id: u64, cx: &mut Context<Self>) {
        use crate::storage::archive_service::ArchiveService;
        use crate::storage::preview_service;
        use crate::ui::views::main_view::{ArchivePreviewInfo, PreviewContent};

        self.state.main_view.preview_content =
            PreviewContent::Archive(ArchivePreviewInfo::default());
        self.state.main_view.preview_text = Some("Loading archive contents...".to_string());

        let ext = path
            .as_path()
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();

        let mut async_cx = cx.to_async();
        let this_weak = cx.weak_entity();
        let path_clone = path.clone();
        let bg = cx.background_executor().spawn(async move {
            if let Ok(info) = preview_service::extract_archive_preview(&path_clone, &ext) {
                return Ok(info);
            }
            let entries = ArchiveService::list_contents(&path_clone)?;
            let entry_count = entries.len();
            let display_entries: Vec<String> = entries.into_iter().take(120).collect();
            Ok::<ArchivePreviewInfo, anyhow::Error>(ArchivePreviewInfo {
                entry_count,
                entries: display_entries,
                uncompressed_size: None,
                compression_ratio: None,
            })
        });
        cx.foreground_executor()
            .spawn(async move {
                match bg.await {
                    Ok(info) => {
                        this_weak
                            .update(&mut async_cx, |this, cx| {
                                if this.state.main_view.preview_request_id != req_id {
                                    return;
                                }
                                let content = if info.entry_count > info.entries.len() {
                                    format!(
                                        "Archive Contents ({})\n\n{}\n\n... and {} more entries",
                                        info.entry_count,
                                        info.entries.join("\n"),
                                        info.entry_count - info.entries.len()
                                    )
                                } else {
                                    format!(
                                        "Archive Contents ({})\n\n{}",
                                        info.entry_count,
                                        info.entries.join("\n")
                                    )
                                };
                                this.state.main_view.preview_text = Some(content);
                                this.state.main_view.preview_content =
                                    PreviewContent::Archive(info);
                                cx.notify();
                            })
                            .ok();
                    }
                    Err(e) => {
                        this_weak
                            .update(&mut async_cx, |this, cx| {
                                if this.state.main_view.preview_request_id != req_id {
                                    return;
                                }
                                this.state.main_view.preview_text = Some(format!(
                                    "Archive Preview\n\nUnable to list archive contents:\n{}",
                                    e
                                ));
                                cx.notify();
                            })
                            .ok();
                    }
                }
            })
            .detach();
    }
    pub fn check_third_party_preview_handler(
        &self,
    ) -> crate::ui::views::main_view::ThirdPartyHandler {
        use crate::ui::views::main_view::ThirdPartyHandler;
        use std::process::Command;
        use std::sync::OnceLock;

        static CACHED_HANDLER: OnceLock<ThirdPartyHandler> = OnceLock::new();
        *CACHED_HANDLER
            .get_or_init(|| {
                if Command::new("peek.exe").arg("--version").output().is_ok() {
                    return ThirdPartyHandler::Peek;
                }
                if Command::new("quicklook.exe").arg("-v").output().is_ok() {
                    return ThirdPartyHandler::QuickLook;
                }
                if Command::new("seer.exe").arg("--version").output().is_ok() {
                    return ThirdPartyHandler::SeerPro;
                }
                ThirdPartyHandler::None
            })
    }

    /// Invoke third-party preview for the currently selected file.
    /// Opens PowerToys Peek, QuickLook, or SeerPro to preview the file.
    pub fn invoke_third_party_preview(&mut self, cx: &mut Context<Self>) {
        use crate::ui::views::main_view::{
            PreviewContent, ThirdPartyHandler, ThirdPartyPreviewInfo,
        };
        use std::process::Command;

        // Get the selected file path
        let selected_path = {
            if let Some(&idx) = self.state.main_view.selected_indices.iter().next() {
                self.state
                    .main_view
                    .items
                    .get(idx)
                    .map(|item| item.path.clone())
            } else {
                None
            }
        };

        let path = match selected_path {
            Some(p) => p,
            None => {
                tracing::debug!("No file selected for third-party preview");
                return;
            }
        };

        let path_str = path.as_path().to_string_lossy().to_string();
        let handler = self.check_third_party_preview_handler();

        // Update preview content state
        self.state.main_view.preview_content = PreviewContent::ThirdParty(ThirdPartyPreviewInfo {
            handler,
            is_available: handler != ThirdPartyHandler::None,
        });

        match handler {
            ThirdPartyHandler::Peek => {
                // PowerToys Peek
                match Command::new("peek.exe")
                    .arg(&path_str)
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .spawn()
                {
                    Ok(_) => {
                        tracing::info!("Invoked PowerToys Peek for: {}", path_str);
                    }
                    Err(e) => {
                        tracing::error!("Failed to invoke Peek: {}", e);
                        self.state.main_view.preview_text = Some(format!(
                            "PowerToys Peek is not available or failed to start.\n\nError: {}",
                            e
                        ));
                    }
                }
            }
            ThirdPartyHandler::QuickLook => {
                // QuickLook (Windows)
                match Command::new("quicklook.exe")
                    .arg(&path_str)
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .spawn()
                {
                    Ok(_) => {
                        tracing::info!("Invoked QuickLook for: {}", path_str);
                    }
                    Err(e) => {
                        tracing::error!("Failed to invoke QuickLook: {}", e);
                        self.state.main_view.preview_text = Some(format!(
                            "QuickLook is not available or failed to start.\n\nError: {}",
                            e
                        ));
                    }
                }
            }
            ThirdPartyHandler::SeerPro => {
                // SeerPro
                match Command::new("seer.exe")
                    .arg(&path_str)
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .spawn()
                {
                    Ok(_) => {
                        tracing::info!("Invoked SeerPro for: {}", path_str);
                    }
                    Err(e) => {
                        tracing::error!("Failed to invoke SeerPro: {}", e);
                        self.state.main_view.preview_text = Some(format!(
                            "SeerPro is not available or failed to start.\n\nError: {}",
                            e
                        ));
                    }
                }
            }
            ThirdPartyHandler::None => {
                // Fall back to built-in shell preview for text-based files
                let ext = path
                    .as_path()
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_lowercase();

                match ext.as_str() {
                    "txt" | "md" | "markdown" | "csv" | "json" | "xml" | "rtf" | "log" | "html"
                    | "htm" => {
                        // Load text preview using the shell preview service
                        self.state.main_view.preview_text =
                            Some("Loading shell preview...".to_string());
                        let mut async_cx = cx.to_async();
                        let this_weak = cx.weak_entity();
                        let path_clone = path.clone();
                        cx.foreground_executor()
                            .spawn(async move {
                                let service = crate::platform::windows::shell_preview_service::ShellPreviewService::new();
                                let result = service.get_preview_via_shell(&path_clone).await;
                                this_weak
                                    .update(&mut async_cx, |this, cx| {
                                        match result {
                                            Ok(text) => {
                                                let preview = if text.len() > 10000 {
                                                    let truncate_at = text
                                                        .char_indices()
                                                        .nth(10000)
                                                        .map(|(i, _)| i)
                                                        .unwrap_or(text.len());
                                                    format!("{}\n\n[Preview truncated at 10,000 characters]", &text[..truncate_at])
                                                } else {
                                                    text
                                                };
                                                this.state.main_view.preview_text = Some(preview);
                                            }
                                            Err(e) => {
                                                this.state.main_view.preview_text = Some(
                                                    format!("Shell Preview Error\n\n{}", e)
                                                );
                                            }
                                        }
                                        cx.notify();
                                    })
                                    .ok();
                            })
                            .detach();
                    }
                    "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" => {
                        // Log that shell preview would be used
                        tracing::info!(
                            "Shell preview (IPreviewHandler) would be used for .{} file: {}",
                            ext,
                            path_str
                        );
                        self.state.main_view.preview_text = Some(
                            format!(
                                "Shell Preview (IPreviewHandler)\n\nFile type: .{}\n\nThe Windows IPreviewHandler COM interface would render this file, but the implementation is in progress.\n\nThis message will be replaced with the actual preview once the COM interop is complete.",
                                ext
                            )
                        );
                    }
                    _ => {
                        self.state.main_view.preview_text = Some(
                            "Third-Party Preview\n\nNo preview handler detected.\n\nInstall one of:\n  - PowerToys Peek (Microsoft PowerToys)\n  - QuickLook (for Windows)\n  - SeerPro\n\nto enable Spacebar preview.".to_string()
                        );
                    }
                }
            }
        }

        cx.notify();
    }

    // === Toggle operations ===

    pub fn toggle_preview_pane(&mut self, cx: &mut Context<Self>) {
        use crate::ui::views::main_view::SidePaneMode;
        self.state.main_view.side_pane = match self.state.main_view.side_pane {
            SidePaneMode::Preview => SidePaneMode::None,
            _ => SidePaneMode::Preview,
        };
        if !matches!(self.state.main_view.side_pane, SidePaneMode::None) {
            self.load_preview_for_selected_item(cx);
        }
        cx.notify();
    }

    /// Toggle the Info/Details pane.
    pub fn toggle_info_pane(&mut self, cx: &mut Context<Self>) {
        use crate::ui::views::main_view::SidePaneMode;
        self.state.main_view.side_pane = match self.state.main_view.side_pane {
            SidePaneMode::Info => SidePaneMode::None,
            _ => SidePaneMode::Info,
        };
        if !matches!(self.state.main_view.side_pane, SidePaneMode::None) {
            self.load_preview_for_selected_item(cx);
        }
        cx.notify();
    }

    pub fn toggle_hidden_files(&mut self, cx: &mut Context<Self>) {
        let settings = self.state.settings.read(cx);
        let current = settings.show_hidden_files();
        self.state.settings.update(cx, move |s, _cx| {
            s.config.preferences.show_hidden_files = !current;
            if let Err(e) = s.config.save() {
                tracing::error!("Failed to save settings: {:?}", e);
            }
        });
        self.state.main_view.show_hidden_files = !current;
        cx.notify();
    }

    pub fn toggle_dot_files(&mut self, cx: &mut Context<Self>) {
        let settings = self.state.settings.read(cx);
        let current = settings.show_dot_files();
        self.state.settings.update(cx, move |s, _cx| {
            s.config.preferences.show_dot_files = !current;
            if let Err(e) = s.config.save() {
                tracing::error!("Failed to save settings: {:?}", e);
            }
        });
        self.state.main_view.show_dot_files = !current;
        cx.notify();
    }

    pub fn toggle_file_extensions(&mut self, cx: &mut Context<Self>) {
        let settings = self.state.settings.read(cx);
        let current = settings.show_file_extensions();
        self.state.settings.update(cx, move |s, _cx| {
            s.config.preferences.show_file_extensions = !current;
            if let Err(e) = s.config.save() {
                tracing::error!("Failed to save settings: {:?}", e);
            }
        });
        self.state.main_view.show_extensions = !current;
        cx.notify();
    }
    pub fn toggle_shelf_pane(&mut self, cx: &mut Context<Self>) {
        self.state.main_view.shelf_visible = !self.state.main_view.shelf_visible;
        cx.notify();
    }
    pub fn toggle_details_pane(&mut self, cx: &mut Context<Self>) {
        use crate::ui::views::main_view::SidePaneMode;
        self.state.main_view.side_pane = match self.state.main_view.side_pane {
            SidePaneMode::Details => SidePaneMode::None,
            _ => SidePaneMode::Details,
        };
        if !matches!(self.state.main_view.side_pane, SidePaneMode::None) {
            self.load_preview_for_selected_item(cx);
        }
        cx.notify();
    }

    pub fn toggle_system_files(&mut self, cx: &mut Context<Self>) {
        let settings = self.state.settings.read(cx);
        let current = settings.show_system_files();
        self.state.settings.update(cx, move |s, _cx| {
            s.config.preferences.show_system_files = !current;
            if let Err(e) = s.config.save() {
                tracing::error!("Failed to save settings: {:?}", e);
            }
        });
        self.state.main_view.show_system_files = !current;
        cx.notify();
    }

    pub fn toggle_split_direction(&mut self, cx: &mut Context<Self>) {
        use crate::core::navigation_manager::PaneLayout;
        use crate::ui::views::main_view::{DualPaneSplit, PaneType};
        self.state.main_view.dual_pane_split = match self.state.main_view.dual_pane_split {
            DualPaneSplit::Horizontal => DualPaneSplit::Vertical,
            DualPaneSplit::Vertical => DualPaneSplit::Horizontal,
        };
        let new_split = self.state.main_view.dual_pane_split.clone();
        let is_dual = self.state.main_view.pane_type == PaneType::Dual;
        if is_dual {
            self.state.navigation.update(cx, |nav, _cx| {
                nav.pane_layout = match new_split {
                    DualPaneSplit::Horizontal => PaneLayout::DualHorizontal,
                    DualPaneSplit::Vertical => PaneLayout::DualVertical,
                };
            });
        }
        cx.notify();
    }
    pub fn toggle_fullscreen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.toggle_fullscreen();
        self.state.is_fullscreen = !self.state.is_fullscreen;
        cx.notify();
    }
    pub fn toggle_view_lock(&mut self, cx: &mut Context<Self>) {
        let active_pane = self.state.active_pane_focus();
        let was_locked = self.state.pane_view(active_pane).view_lock_enabled;
        let new_locked = !was_locked;

        self.state.main_view.view_lock_enabled = new_locked;
        self.state.secondary_view.view_lock_enabled = new_locked;

        let path = self.state.pane_view(active_pane).primary_path.clone();
        let view_mode = self.state.pane_view(active_pane).view_mode;
        let zoom_level = self.state.pane_view(active_pane).zoom_level;
        let sort_col = self.state.pane_view(active_pane).sort.column.clone();
        let sort_asc = self.state.pane_view(active_pane).sort.ascending;
        let folders_first = self.state.pane_view(active_pane).sort.folders_first;
        let files_first = self.state.pane_view(active_pane).sort.files_first;
        let group_by = self.state.pane_view(active_pane).group_by;
        let group_ascending = self.state.pane_view(active_pane).group_ascending;
        let settings = self.state.settings.clone();

        settings.update(cx, move |s, _cx| {
            if new_locked {
                s.config.set_folder_preferences(
                    &path,
                    crate::config::config::FolderPreferences {
                        view_mode,
                        zoom_level,
                        sort_by: sort_col,
                        sort_ascending: sort_asc,
                        folder_on_top: folders_first,
                        files_first,
                        group_by,
                        group_ascending,
                        view_locked: true,
                    },
                );
            } else if let Some(existing) = s
                .config
                .folder_preferences
                .get_mut(&path.to_string_lossy().into_owned())
            {
                existing.view_locked = false;
            }
            let _ = s.config.save();
        });

        if let Some(crate::ui::components::dialogs::DialogType::ZoomSlider {
            ref mut is_locked,
            ..
        }) = self.state.active_dialog
        {
            *is_locked = new_locked;
        }

        cx.notify();
    }

    /// Switch the right-click menu presentation (Settings › General).
    pub fn set_context_menu_style(
        &mut self,
        style: crate::config::config::ContextMenuStyle,
        cx: &mut Context<Self>,
    ) {
        let settings = self.state.settings.clone();
        settings.update(cx, |s, _cx| {
            s.config.preferences.context_menu_style = style;
            let _ = s.config.save();
        });
        cx.notify();
    }

    /// Switch between the modern redesigned Files Properties panel and the original Windows classic Properties dialog.
    pub fn set_use_classic_properties_dialog(
        &mut self,
        use_classic: bool,
        cx: &mut Context<Self>,
    ) {
        let settings = self.state.settings.clone();
        settings.update(cx, |s, _cx| {
            s.config.preferences.use_classic_properties_dialog = use_classic;
            let _ = s.config.save();
        });
        cx.notify();
    }

    pub fn toggle_setting(&mut self, key: &str, cx: &mut Context<Self>) {
        // Handle toolbar button visibility toggles (stored in main_view, not config)
        if key.starts_with("toolbar_") {
            let button_id = key.strip_prefix("toolbar_").unwrap_or(key);
            self.state.main_view.toolbar_customization.toggle(button_id);
            cx.notify();
            return;
        }

        let mut needs_refresh = false;
        let mut needs_resort = false;
        let settings = self.state.settings.clone();
        settings.update(cx, |s, _cx| {
            match key {
                "open_tab_in_existing_instance" => {
                    s.config.session.open_tab_in_existing_instance =
                        !s.config.session.open_tab_in_existing_instance
                }
                "always_switch_to_new_tab" => {
                    s.config.session.always_switch_to_new_tab =
                        !s.config.session.always_switch_to_new_tab
                }
                "mru_tab_cycle" => s.config.session.mru_tab_cycle = !s.config.session.mru_tab_cycle,
                "widget_quick_access" => {
                    s.config.home_widgets.show_quick_access =
                        !s.config.home_widgets.show_quick_access
                }
                "widget_drives" => {
                    s.config.home_widgets.show_drives = !s.config.home_widgets.show_drives
                }
                "widget_network" => {
                    s.config.home_widgets.show_network_locations =
                        !s.config.home_widgets.show_network_locations
                }
                "widget_file_tags" => {
                    s.config.home_widgets.show_file_tags = !s.config.home_widgets.show_file_tags
                }
                "widget_recent_files" => {
                    s.config.home_widgets.show_recent_files =
                        !s.config.home_widgets.show_recent_files
                }
                "ctx_show_open_in_new_tab" => {
                    s.config.preferences.ctx_show_open_in_new_tab =
                        !s.config.preferences.ctx_show_open_in_new_tab
                }
                "ctx_show_open_in_new_window" => {
                    s.config.preferences.ctx_show_open_in_new_window =
                        !s.config.preferences.ctx_show_open_in_new_window
                }
                "ctx_show_open_in_new_pane" => {
                    s.config.preferences.ctx_show_open_in_new_pane =
                        !s.config.preferences.ctx_show_open_in_new_pane
                }
                "ctx_show_copy_path" => {
                    s.config.preferences.ctx_show_copy_path =
                        !s.config.preferences.ctx_show_copy_path
                }
                "ctx_show_create_folder_with_selection" => {
                    s.config.preferences.ctx_show_create_folder_with_selection =
                        !s.config.preferences.ctx_show_create_folder_with_selection
                }
                "ctx_show_create_shortcut" => {
                    s.config.preferences.ctx_show_create_shortcut =
                        !s.config.preferences.ctx_show_create_shortcut
                }
                "ctx_show_pin_to_sidebar" => {
                    s.config.preferences.ctx_show_pin_to_sidebar =
                        !s.config.preferences.ctx_show_pin_to_sidebar
                }
                "ctx_show_compression_options" => {
                    s.config.preferences.ctx_show_compression_options =
                        !s.config.preferences.ctx_show_compression_options
                }
                "ctx_show_send_to" => {
                    s.config.preferences.ctx_show_send_to = !s.config.preferences.ctx_show_send_to
                }
                "ctx_show_open_terminal" => {
                    s.config.preferences.ctx_show_open_terminal =
                        !s.config.preferences.ctx_show_open_terminal
                }
                "ctx_show_edit_tags" => {
                    s.config.preferences.ctx_show_edit_tags =
                        !s.config.preferences.ctx_show_edit_tags
                }
                "move_shell_extensions_to_submenu" => {
                    s.config.preferences.move_shell_extensions_to_submenu =
                        !s.config.preferences.move_shell_extensions_to_submenu
                }
                "enable_smooth_scrolling" => {
                    s.config.preferences.enable_smooth_scrolling =
                        !s.config.preferences.enable_smooth_scrolling
                }
                "reverse_tab_scroll_direction" => {
                    s.config.preferences.reverse_tab_scroll_direction =
                        !s.config.preferences.reverse_tab_scroll_direction
                }
                "show_file_extensions" => {
                    s.config.preferences.show_file_extensions =
                        !s.config.preferences.show_file_extensions
                }
                "show_hidden_files" => {
                    s.config.preferences.show_hidden_files = !s.config.preferences.show_hidden_files;
                    needs_refresh = true;
                }
                "show_dot_files" => {
                    s.config.preferences.show_dot_files = !s.config.preferences.show_dot_files;
                    needs_refresh = true;
                }
                "show_system_files" => {
                    s.config.preferences.show_system_files = !s.config.preferences.show_system_files;
                    needs_refresh = true;
                }
                "show_alternate_data_streams" => {
                    s.config.preferences.show_alternate_data_streams =
                        !s.config.preferences.show_alternate_data_streams
                }
                "show_thumbnails" => {
                    s.config.preferences.show_thumbnails = !s.config.preferences.show_thumbnails
                }
                "show_checkboxes_when_selecting" => {
                    s.config.preferences.show_checkboxes_when_selecting =
                        !s.config.preferences.show_checkboxes_when_selecting
                }
                "show_button_tooltips" => {
                    s.config.preferences.show_button_tooltips =
                        !s.config.preferences.show_button_tooltips
                }
                "use_classic_properties_dialog" => {
                    s.config.preferences.use_classic_properties_dialog =
                        !s.config.preferences.use_classic_properties_dialog
                }
                "open_properties_in_separate_window" => {
                    s.config.preferences.open_properties_in_separate_window =
                        !s.config.preferences.open_properties_in_separate_window
                }
                "show_file_extension_warning" => {
                    s.config.preferences.show_file_extension_warning =
                        !s.config.preferences.show_file_extension_warning
                }
                "confirm_delete" => {
                    s.config.preferences.confirm_delete = !s.config.preferences.confirm_delete
                }
                "mica_enabled" => {
                    s.config.appearance.mica_enabled = !s.config.appearance.mica_enabled
                }
                "mica_alt" => s.config.appearance.mica_alt = !s.config.appearance.mica_alt,
                "transparent_window" => {
                    s.config.appearance.transparent_window = !s.config.appearance.transparent_window
                }
                "show_shelf_button" => {
                    s.config.appearance.show_shelf_button = !s.config.appearance.show_shelf_button
                }
                "show_toolbar_labels" => {
                    s.config.appearance.show_toolbar_labels =
                        !s.config.appearance.show_toolbar_labels
                }
                "show_tab_actions" => {
                    s.config.appearance.show_tab_actions = !s.config.appearance.show_tab_actions
                }
                "show_toolbar" => {
                    s.config.appearance.show_toolbar = !s.config.appearance.show_toolbar
                }
                "show_status_bar" => {
                    s.config.appearance.show_status_bar = !s.config.appearance.show_status_bar
                }
                "always_open_dual_pane_in_new_tab" => {
                    s.config.view.always_open_dual_pane_in_new_tab =
                        !s.config.view.always_open_dual_pane_in_new_tab
                }
                "adaptive_layout_enabled" => {
                    s.config.view.adaptive_layout_enabled = !s.config.view.adaptive_layout_enabled
                }
                "sync_folder_preferences" => {
                    s.config.view.sync_folder_preferences = !s.config.view.sync_folder_preferences
                }
                "folder_on_top" => {
                    s.config.view.folder_on_top = !s.config.view.folder_on_top;
                    s.config.view.sort_priority = if s.config.view.folder_on_top {
                        "folders_first".to_string()
                    } else {
                        "together".to_string()
                    };
                    needs_resort = true;
                }
                "sort_descending" => {
                    s.config.view.sort_ascending = !s.config.view.sort_ascending;
                    needs_resort = true;
                }
                "group_descending" => {
                    s.config.view.group_ascending = !s.config.view.group_ascending;
                    needs_resort = true;
                }
                "show_date_column" => {
                    s.config.view.show_date_column = !s.config.view.show_date_column
                }
                "show_date_created_column" => {
                    s.config.view.show_date_created_column =
                        !s.config.view.show_date_created_column
                }
                "show_type_column" => {
                    s.config.view.show_type_column = !s.config.view.show_type_column
                }
                "show_size_column" => {
                    s.config.view.show_size_column = !s.config.view.show_size_column
                }
                "show_tag_column" => {
                    s.config.view.show_tag_column = !s.config.view.show_tag_column
                }
                "auto_size_columns" => {
                    s.config.view.auto_size_columns = !s.config.view.auto_size_columns
                }
                "calculate_folder_sizes" => {
                    s.config.view.calculate_folder_sizes = !s.config.view.calculate_folder_sizes
                }
                "index_all_drives_folder_sizes" => {
                    s.config.view.index_all_drives_folder_sizes =
                        !s.config.view.index_all_drives_folder_sizes
                }
                "open_files_with_single_click" => {
                    s.config.actions.open_files_with_single_click =
                        !s.config.actions.open_files_with_single_click
                }
                "open_folders_with_single_click" => {
                    s.config.actions.open_folders_with_single_click =
                        !s.config.actions.open_folders_with_single_click
                }
                "open_folders_in_columns_with_single_click" => {
                    s.config.actions.open_folders_in_columns_with_single_click =
                        !s.config.actions.open_folders_in_columns_with_single_click
                }
                "open_folders_in_new_tab" => {
                    s.config.actions.open_folders_in_new_tab =
                        !s.config.actions.open_folders_in_new_tab
                }
                "select_files_on_hover" => {
                    s.config.actions.select_files_on_hover =
                        !s.config.actions.select_files_on_hover
                }
                "double_click_empty_space_go_up" => {
                    s.config.actions.double_click_empty_space_go_up =
                        !s.config.actions.double_click_empty_space_go_up
                }
                "scroll_to_previous_folder_when_navigating_up" => {
                    s.config.actions.scroll_to_previous_folder_when_navigating_up =
                        !s.config.actions.scroll_to_previous_folder_when_navigating_up
                }
                "show_fps_telemetry" => {
                    s.config.devtools.show_fps_telemetry = !s.config.devtools.show_fps_telemetry
                }
                "open_on_windows_startup" => {
                    s.config.experimental.open_on_windows_startup =
                        !s.config.experimental.open_on_windows_startup
                }
                "leave_app_running_in_background" => {
                    s.config.experimental.leave_app_running_in_background =
                        !s.config.experimental.leave_app_running_in_background
                }
                "verify_copied_files" => {
                    s.config.experimental.verify_copied_files =
                        !s.config.experimental.verify_copied_files;
                    crate::core::transfer::set_transfer_options(
                        s.config.experimental.verify_copied_files,
                        s.config.experimental.copy_speed_limit_mbps,
                    );
                }
                "show_system_tray_icon" => {
                    s.config.experimental.show_system_tray_icon =
                        !s.config.experimental.show_system_tray_icon
                }
                "set_as_default_file_manager" => {
                    s.config.experimental.set_as_default_file_manager =
                        !s.config.experimental.set_as_default_file_manager
                }
                "replace_open_file_dialog" => {
                    s.config.experimental.replace_open_file_dialog =
                        !s.config.experimental.replace_open_file_dialog
                }
                "enable_thumbnail_cache" => {
                    s.config.experimental.enable_thumbnail_cache =
                        !s.config.experimental.enable_thumbnail_cache
                }
                "show_flatten_options" => {
                    s.config.experimental.show_flatten_options =
                        !s.config.experimental.show_flatten_options
                }
                _ => {}
            }
            let _ = s.config.save();
        });

        // Sync view preferences and column visibility flags with both panes
        let (
            show_extensions,
            show_hidden,
            show_dot,
            show_sys,
            folder_on_top,
            files_first,
            sort_asc,
            group_asc,
            show_date,
            show_type,
            show_size,
        ) = {
            let cfg = &self.state.settings.read(cx).config;
            (
                cfg.preferences.show_file_extensions,
                cfg.preferences.show_hidden_files,
                cfg.preferences.show_dot_files,
                cfg.preferences.show_system_files,
                cfg.view.sort_priority == "folders_first"
                    || (cfg.view.folder_on_top
                        && cfg.view.sort_priority != "files_first"
                        && cfg.view.sort_priority != "together"),
                cfg.view.sort_priority == "files_first",
                cfg.view.sort_ascending,
                cfg.view.group_ascending,
                cfg.view.show_date_column,
                cfg.view.show_type_column,
                cfg.view.show_size_column,
            )
        };
        for view in [&mut self.state.main_view, &mut self.state.secondary_view] {
            view.show_extensions = show_extensions;
            view.show_hidden_files = show_hidden;
            view.show_dot_files = show_dot;
            view.show_system_files = show_sys;
            view.sort.folders_first = folder_on_top;
            view.sort.files_first = files_first;
            view.sort.ascending = sort_asc;
            view.group_ascending = group_asc;
            view.column_visibility.date = show_date;
            view.column_visibility.type_col = show_type;
            view.column_visibility.size = show_size;
            if needs_resort {
                view.apply_sort();
            }
            view.bump_items_revision();
        }

        if matches!(key, "mica_enabled" | "mica_alt" | "transparent_window") {
            let appearance = self.state.settings.read(cx).config().appearance.clone();
            crate::ui::constants::ThemePalette::apply_from_appearance(&appearance);
        }

        if matches!(
            key,
            "open_on_windows_startup"
                | "set_as_default_file_manager"
                | "replace_open_file_dialog"
                | "show_system_tray_icon"
        ) {
            let exp = self.state.settings.read(cx).config().experimental.clone();
            let key_owned = key.to_string();
            let mut async_cx = cx.to_async();
            let weak = cx.weak_entity();
            let bg = cx.background_executor().spawn(async move {
                match key_owned.as_str() {
                    "open_on_windows_startup" => {
                        use crate::core::startup_service::{StartupConfig, StartupService};
                        let res = if exp.open_on_windows_startup {
                            StartupService::enable(&StartupConfig::default())
                        } else {
                            StartupService::disable()
                        };
                        if res.success {
                            Ok(if exp.open_on_windows_startup {
                                "Enabled Windows startup launch".to_string()
                            } else {
                                "Disabled Windows startup launch".to_string()
                            })
                        } else {
                            Err(anyhow::anyhow!(
                                res.error.unwrap_or_else(|| "Unknown startup error".to_string())
                            ))
                        }
                    }
                    "set_as_default_file_manager" => {
                        #[cfg(windows)]
                        {
                            let svc = crate::platform::windows::default_file_manager_service::DefaultFileManagerService::new();
                            if exp.set_as_default_file_manager {
                                svc.set_as_default().map(|_| "Registered as default file manager".to_string())
                            } else {
                                svc.remove_as_default().map(|_| "Restored Windows Explorer as default".to_string())
                            }
                        }
                        #[cfg(not(windows))]
                        Ok("Default file manager setting saved".to_string())
                    }
                    "replace_open_file_dialog" => {
                        let mut svc = crate::core::dialog_replacement_service::DialogReplacementService::new();
                        let exe = std::env::current_exe()
                            .map(|p| p.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        let res = if exp.replace_open_file_dialog {
                            svc.register(&exe).map(|_| "Enabled Open/Save dialog replacement".to_string())
                        } else {
                            svc.unregister().map(|_| "Disabled Open/Save dialog replacement".to_string())
                        };
                        res.map_err(|e| anyhow::anyhow!(e))
                    }
                    "show_system_tray_icon" => {
                        let mut svc = crate::core::tray_service::SystemTrayManager::new();
                        let res = if exp.show_system_tray_icon {
                            svc.initialize("Files-Rust").map(|_| "System tray icon enabled".to_string())
                        } else {
                            svc.remove_icon().map(|_| "System tray icon hidden".to_string())
                        };
                        res.map_err(|e| anyhow::anyhow!(e))
                    }
                    _ => Ok(String::new()),
                }
            });
            cx.foreground_executor()
                .spawn(async move {
                    let res = bg.await;
                    let _ = weak.update(&mut async_cx, |this, cx| match res {
                        Ok(msg) if !msg.is_empty() => this.push_toast(
                            msg,
                            crate::ui::components::status_center::ToastSeverity::Success,
                            cx,
                        ),
                        Err(e) => this.push_toast(
                            format!("Setting failed: {}", e),
                            crate::ui::components::status_center::ToastSeverity::Warning,
                            cx,
                        ),
                        _ => {}
                    });
                })
                .detach();
        }

        let show_chk = self
            .state
            .settings
            .read(cx)
            .config
            .preferences
            .show_checkboxes_when_selecting;
        let sel_mode = if show_chk {
            crate::ui::views::main_view::SelectionMode::Checkbox
        } else {
            crate::ui::views::main_view::SelectionMode::Normal
        };
        self.state.main_view.selection_mode = sel_mode.clone();
        self.state.secondary_view.selection_mode = sel_mode;

        if key == "index_all_drives_folder_sizes"
            && self.state.settings.read(cx).config.view.index_all_drives_folder_sizes
        {
            self.trigger_index_all_drives(false, cx);
        }

        if needs_refresh {
            if matches!(
                self.state.main_view.target,
                crate::ui::views::types::ViewTarget::Directory(_)
            ) {
                let p = self.state.main_view.primary_path.clone();
                self.navigate_pane(p, crate::core::navigation_manager::PaneFocus::Primary, cx);
            }
            if matches!(
                self.state.main_view.pane_type,
                crate::ui::views::main_view::PaneType::Dual
            ) && matches!(
                self.state.secondary_view.target,
                crate::ui::views::types::ViewTarget::Directory(_)
            ) {
                self.refresh_secondary_pane(cx);
            }
        } else if needs_resort {
            self.state.main_view.apply_sort();
            self.state.main_view.bump_items_revision();
            self.sync_pane_selection_model(crate::core::navigation_manager::PaneFocus::Primary, cx);
            if matches!(
                self.state.main_view.pane_type,
                crate::ui::views::main_view::PaneType::Dual
            ) {
                self.state.secondary_view.apply_sort();
                self.state.secondary_view.bump_items_revision();
                self.sync_pane_selection_model(
                    crate::core::navigation_manager::PaneFocus::Secondary,
                    cx,
                );
            }
        }
        cx.notify();
    }

    /// Trigger a background pass that indexes folder sizes across all local fixed drives once
    /// and stores them in the persistent mtime-hashed cache.
    pub fn trigger_index_all_drives(&mut self, force_full: bool, cx: &mut Context<Self>) {
        #[cfg(windows)]
        let cached_roots: Vec<std::path::PathBuf> = {
            use crate::platform::windows::drive_service::DriveType;
            self.state
                .main_view
                .cached_drives
                .iter()
                .filter(|d| d.is_ready && matches!(d.drive_type, DriveType::Fixed))
                .map(|d| d.root.as_path().to_path_buf())
                .collect()
        };
        #[cfg(not(windows))]
        let cached_roots: Vec<std::path::PathBuf> = Vec::new();

        let progress_engine = self.state.progress_engine.clone();
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();

        let bg = cx.background_executor().spawn(async move {
            #[allow(unused_mut)]
            let mut roots = cached_roots;
            #[cfg(windows)]
            if roots.is_empty() {
                use crate::platform::windows::drive_service::DriveType;
                for d in crate::platform::windows::drive_service::enumerate_drives() {
                    if d.is_ready && matches!(d.drive_type, DriveType::Fixed) {
                        roots.push(d.root.as_path().to_path_buf());
                    }
                }
            }
            if force_full {
                roots
            } else {
                crate::storage::folder_size::uncached_non_rotational_roots(&roots)
            }
        });

        cx.foreground_executor()
            .spawn(async move {
                let roots_to_scan = bg.await;
                if roots_to_scan.is_empty() {
                    return;
                }
                let total = roots_to_scan.len().max(1) as u64;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    this.state.status_center.push_notification(
                        "Indexing folder sizes".to_string(),
                        format!(
                            "Scanning {} drive(s) in the background…",
                            roots_to_scan.len()
                        ),
                        crate::ui::components::status_center::ToastSeverity::Info,
                        None,
                    );
                    this.sync_status_center_dialog();
                    cx.notify();
                });

                use crate::core::progress::OpKind;
                let job_id = progress_engine
                    .start_job_with_meta(
                        "Indexing drive folder sizes".to_string(),
                        OpKind::Index,
                        None,
                        total,
                    )
                    .await;
                crate::storage::folder_size::index_all_drives_background_with_progress(
                    roots_to_scan,
                    force_full,
                    Some((progress_engine, job_id)),
                );
            })
            .detach();
    }

    /// Clear the persistent & in-memory folder size cache.
    pub fn clear_folder_size_cache(&mut self, cx: &mut Context<Self>) {
        crate::storage::folder_size::clear_cache();
        self.state.status_center.push_notification(
            "Folder Size Cache Cleared".to_string(),
            "Cleared persistent folder size index.".to_string(),
            crate::ui::components::status_center::ToastSeverity::Info,
            None,
        );
        cx.notify();
    }
    pub(crate) fn load_folder_preview(&mut self, path: FilesPath, cx: &mut Context<Self>) {
        use crate::ui::views::main_view::{FolderPreviewItem, PreviewContent};

        self.state.main_view.preview_request_id =
            self.state.main_view.preview_request_id.wrapping_add(1);
        let req_id = self.state.main_view.preview_request_id;
        self.state.main_view.side_pane_bouncy_scroll.set_immediate_offset(0.0);
        self.state
            .main_view
            .side_pane_scroll_handle
            .set_offset(gpui::point(px(0.0), px(0.0)));
        self.state.main_view.peek_bouncy_scroll.set_immediate_offset(0.0);
        self.state
            .main_view
            .peek_scroll_handle
            .set_offset(gpui::point(px(0.0), px(0.0)));

        let mut async_cx = cx.to_async();
        let this_weak = cx.weak_entity();
        let path_clone = path.clone();

        let bg = cx.background_executor().spawn(async move {
            let mut items = Vec::new();
            let mut subfolders = 0usize;
            let mut files = 0usize;
            let mut total_size = 0u64;

            if let Ok(entries) = std::fs::read_dir(path_clone.as_path()) {
                for entry in entries.filter_map(|e| e.ok()).take(200) {
                    let name = entry.file_name().to_string_lossy().to_string();
                    let meta = entry.metadata().ok();
                    let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
                    let size = if is_dir {
                        0
                    } else {
                        meta.as_ref().map(|m| m.len()).unwrap_or(0)
                    };
                    if is_dir {
                        subfolders += 1;
                    } else {
                        files += 1;
                        total_size += size;
                    }
                    if items.len() < 64 {
                        let modified = meta
                            .and_then(|m| m.modified().ok())
                            .map(|st| {
                                let dt: chrono::DateTime<chrono::Local> = st.into();
                                dt.format("%Y-%m-%d %H:%M").to_string()
                            });
                        let ext = if is_dir {
                            "Folder".to_string()
                        } else {
                            entry
                                .path()
                                .extension()
                                .and_then(|e| e.to_str())
                                .map(|s| s.to_uppercase())
                                .unwrap_or_else(|| "File".to_string())
                        };
                        items.push(FolderPreviewItem {
                            name,
                            is_dir,
                            path: FilesPath::from(entry.path()),
                            size,
                            modified,
                            ext,
                        });
                    }
                }
            }
            items.sort_by(|a, b| {
                b.is_dir
                    .cmp(&a.is_dir)
                    .then_with(|| crate::ui::views::helpers::natural_cmp(&a.name, &b.name))
            });
            let recursive_total = crate::storage::folder_size::cached_size(path_clone.as_path())
                .unwrap_or_else(|| {
                    crate::storage::folder_size::compute_and_store(path_clone.as_path())
                });
            (items, subfolders, files, recursive_total.max(total_size))
        });

        cx.foreground_executor()
            .spawn(async move {
                let (items, subfolders, files, total_size) = bg.await;
                this_weak
                    .update(&mut async_cx, |this, cx| {
                        if this.state.main_view.preview_request_id != req_id {
                            return;
                        }
                        this.state.main_view.details_cache.folder_subfolders = subfolders;
                        this.state.main_view.details_cache.folder_files = files;
                        this.state.main_view.details_cache.folder_total_size = total_size;
                        this.state.main_view.preview_content = PreviewContent::Folder(items);
                        this.state.main_view.preview_text = Some(format!(
                            "{} folders, {} files",
                            subfolders, files
                        ));
                        cx.notify();
                    })
                    .ok();
            })
            .detach();
    }
    pub fn toggle_shortcut_overlay(&mut self, cx: &mut Context<Self>) {
        self.state.show_shortcut_overlay = !self.state.show_shortcut_overlay;
        cx.notify();
    }

    /// Undo the last file operation (Ctrl+Z).
    /// Stack pop happens on the UI thread; the blocking filesystem mutation
    /// runs on the background executor, then the outcome is committed back
    /// on the foreground with a view refresh — the UI thread never blocks.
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
        if self.state.main_view.selected_indices.is_empty() {
            return;
        }
        let indices = self
            .state
            .main_view
            .selected_indices
            .iter()
            .cloned()
            .collect();
        self.state.active_dialog = Some(DialogType::BulkRename {
            item_indices: indices,
        });
        cx.notify();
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

    fn detect_rename_conflict(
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

    fn format_meta_timestamp(meta: Option<&std::fs::Metadata>) -> String {
        meta.and_then(|m| m.modified().ok())
            .map(|t| crate::ui::views::helpers::format_system_time(Some(t)))
            .unwrap_or_else(|| "—".to_string())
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
        if let Err(e) = self.state.undo_redo.perform(Box::new(action)) {
            tracing::error!("Failed to rename {:?} to {:?}: {}", old_path, new_path, e);
            self.state.status_center.push_notification(
                "Rename Failed".to_string(),
                format!("Could not rename to \"{}\": {}", new_name, e),
                crate::ui::components::status_center::ToastSeverity::Error,
                None,
            );
            cx.notify();
            return;
        }

        let new_fp = FilesPath::new(new_path.clone());
        let view = self.state.pane_view_mut(pane_focus);
        if replace_existing {
            // Remove any displaced existing item before updating `old_path` -> `new_fp`.
            let old_target = old_path.as_path();
            view.items
                .retain(|it| it.path.as_path() == old_target || it.path.as_path() != new_path.as_path());
            view.tree_top_items
                .retain(|it| it.path.as_path() == old_target || it.path.as_path() != new_path.as_path());
            for children in view.tree_children_cache.values_mut() {
                children.retain(|it| {
                    it.path.as_path() == old_target || it.path.as_path() != new_path.as_path()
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
        // Sync top-level snapshot & tree cache if present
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
        self.state.pane_file_items(pane_focus).update(cx, |m, _| {
            m.items = updated_items;
        });
        self.state.status_center.push_notification(
            "Renamed".to_string(),
            format!("Renamed to \"{}\"", new_name),
            crate::ui::components::status_center::ToastSeverity::Success,
            None,
        );
        cx.notify();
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

    pub fn show_context_menu(
        &mut self,
        item_index: Option<usize>,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Clamp the menu inside the viewport (flip-up when near the bottom
        // edge) so tall menus never spill past the window like before.
        let vp = window.viewport_size();
        // Viewport-derived menu cap: tall (Expanded) menus scroll internally
        // instead of spilling past the main view, even on tiny windows.
        let max_h = (f32::from(vp.height) - 16.0).max(200.0);
        // Single settings read for the style: Expanded inlines the whole
        // classic list, so it reserves the full viewport (the menu body
        // scrolls internally past max_h instead of spilling).
        let menu_style = self
            .state
            .settings
            .read(cx)
            .config
            .preferences
            .context_menu_style;
        let expanded = menu_style == crate::config::config::ContextMenuStyle::Expanded;
        let est_h: f32 = if expanded {
            max_h
        } else if item_index.is_some() {
            720.0
        } else {
            380.0
        };
        let mut x: f32 = position.x.into();
        let mut y: f32 = position.y.into();
        let vpw: f32 = vp.width.into();
        let vph: f32 = vp.height.into();
        let top_limit = 40.0f32; // Below ribbon
        let bottom_limit = (vph - 36.0).max(top_limit + 120.0); // Above status bar
        if x + 300.0 > vpw {
            x = (vpw - 300.0).max(8.0);
        }
        if y + est_h > bottom_limit {
            y = (bottom_limit - est_h).max(top_limit);
        }
        let position = Point { x: px(x), y: px(y) };
        // Flyouts open left when there is no room on the right.
        let flip = x + 292.0 + 268.0 > vpw;
        // Pre-read selection data to avoid view.read(cx) crash during dialog render
        let selected_indices = &self.state.main_view.selected_indices;
        let has_selection = !selected_indices.is_empty();
        let selected_path = selected_indices
            .iter()
            .next()
            .and_then(|&idx| self.state.main_view.items.get(idx))
            .map(|item| item.path.clone());
        let selected_count = selected_indices.len();
        let is_dir = item_index
            .and_then(|idx| self.state.main_view.items.get(idx))
            .map(|item| {
                matches!(
                    item.file_type,
                    crate::storage::storage::FileType::Directory
                )
            })
            .unwrap_or(false);

        // A menu opening on top kills any visible hover tooltip (Files never
        // shows the preview popup above an open context menu). It also
        // invalidates any in-flight flyout timers from a previous menu.
        self.hover_tooltip = None;
        self.hover_item_index = None;
        self.hover_timer_task = None;
        self.submenu_grace = None;
        self.submenu_intent = None;
        self.state.context_menu_gen = self.state.context_menu_gen.wrapping_add(1);
        self.state.submenu_entrance_progress = 1.0;

        let active_view = self.state.active_view();
        let selected_paths: Vec<std::path::PathBuf> = active_view
            .selected_indices
            .iter()
            .filter_map(|&idx| active_view.items.get(idx))
            .map(|item| item.path.as_path().to_path_buf())
            .collect();
        let current_dir_fp = active_view.primary_path.clone();
        let current_dir: std::path::PathBuf = current_dir_fp.as_path().to_path_buf();

        // "Windows classic" style: skip the GPUI menu entirely and show the
        // native shell popup (real verbs, real owners, zero porting).
        #[cfg(windows)]
        {
            if menu_style == crate::config::config::ContextMenuStyle::WindowsClassic {
                let (sx, sy) = {
                    use windows::Win32::Foundation::POINT;
                    use windows::Win32::Graphics::Gdi::ClientToScreen;
                    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
                    let hwnd = unsafe { GetForegroundWindow() };
                    let mut pt = POINT {
                        x: f32::from(position.x) as i32,
                        y: f32::from(position.y) as i32,
                    };
                    if unsafe { ClientToScreen(hwnd, &mut pt) }.as_bool() {
                        (pt.x, pt.y)
                    } else {
                        (i32::MIN, i32::MIN)
                    }
                };
                std::thread::spawn(move || {
                    crate::platform::windows::shell_menu_service::show_classic_menu(
                        selected_paths,
                        current_dir,
                        sx,
                        sy,
                    );
                });
                return;
            }
        }

        let current_sort = self.state.active_view().sort.column.clone();
        let current_group = self.state.active_view().group_by;
        let pin_target = selected_path.as_ref().unwrap_or(&current_dir_fp);
        let is_pinned_to_sidebar = self.state.sidebar.sections.iter().any(|sec| {
            sec.items.iter().any(|item| {
                if let crate::ui::components::sidebar_state::SidebarItemId::Pinned(ref path) =
                    item.id
                {
                    path == pin_target
                } else {
                    false
                }
            })
        });
        let available_tags = self.state.settings.read(cx).config.tag_definitions.clone();
        let item_tags: Vec<String> = if let Some(idx) = item_index {
            let av = self.state.active_view();
            av.items
                .get(idx)
                .and_then(|item| av.item_tags(item))
                .map(|t| t.to_vec())
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        self.state.active_dialog = Some(crate::ui::components::dialogs::DialogType::ContextMenu {
            item_index,
            position,
            has_selection,
            selected_path,
            selected_count,
            is_dir,
            open_submenu: None,
            selected_paths,
            current_dir,
            classic: None,
            classic_loading: false,
            classic_open: Vec::new(),
            flip,
            expanded,
            max_h,
            win_w: vpw,
            win_h: vph,
            scroll_offset: 0.0,
            current_sort,
            current_group,
            is_pinned_to_sidebar,
            available_tags,
            item_tags,
        });
        // Preload the classic items the moment the menu opens (all styles):
        // phase 1 (labels) lands in ~50ms so the flyout renders instantly on
        // hover; phase 2 fills in the real icons right after.
        #[cfg(windows)]
        {
            if let Some(crate::ui::components::dialogs::DialogType::ContextMenu {
                selected_paths,
                current_dir,
                ..
            }) = self.state.active_dialog.as_ref()
            {
                let lp = selected_paths.clone();
                let ld = current_dir.clone();
                self.load_classic_entries(lp, ld, cx);
            }
        }
        self.menu_tip = None;
        cx.notify();
    }

    /// Switch the open flyout submenu inside the context menu (hover-driven,
    /// Files-community parity). No-op unless a context menu is showing.
    pub fn set_open_submenu(
        &mut self,
        kind: Option<crate::ui::components::dialogs::SubmenuKind>,
        cx: &mut Context<Self>,
    ) {
        // Any submenu (re)entry invalidates a pending grace-close AND any
        // pending intent-switch.
        self.submenu_grace_cancel();
        self.submenu_intent_cancel();
        let mut start_load: Option<(Vec<std::path::PathBuf>, std::path::PathBuf)> = None;
        if let Some(crate::ui::components::dialogs::DialogType::ContextMenu {
            open_submenu,
            selected_paths,
            current_dir,
            classic_open,
            ..
        }) = self.state.active_dialog.as_mut()
        {
            if *open_submenu != kind {
                *open_submenu = kind;
                cx.notify();
            }
            // Leaving "Show more options" collapses nested classic paths.
            if kind != Some(crate::ui::components::dialogs::SubmenuKind::ShowMore) {
                classic_open.clear();
            }
            // "Show more options" loads the real classic items on first hover
            // (Files expands them inline). Runs on a background task; the
            // dialog re-renders when they arrive.
            if kind == Some(crate::ui::components::dialogs::SubmenuKind::ShowMore) {
                start_load = Some((selected_paths.clone(), current_dir.clone()));
            }
        }
        if let Some((lp, ld)) = start_load {
            self.load_classic_entries(lp, ld, cx);
        }
    }

    /// Load the real classic shell items on a background task. Used by the
    /// ShowMore first-hover and by Expanded-style menus at open time.
    pub fn load_classic_entries(
        &mut self,
        paths: Vec<std::path::PathBuf>,
        dir: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        let should_load = matches!(
            self.state.active_dialog.as_ref(),
            Some(crate::ui::components::dialogs::DialogType::ContextMenu {
                classic: None,
                classic_loading: false,
                ..
            })
        );
        if !should_load {
            return;
        }
        if let Some(crate::ui::components::dialogs::DialogType::ContextMenu {
            classic_loading,
            classic_open,
            ..
        }) = self.state.active_dialog.as_mut()
        {
            *classic_loading = true;
            *classic_open = Vec::new();
        }
        let mut async_app = cx.to_async();
        let task = cx.spawn(
            move |weak: WeakEntity<Self>, _: &mut AsyncApp| async move {
                // Phase 1: labels/states only on background thread (no UI-thread COM block).
                let p1_paths = paths.clone();
                let p1_dir = dir.clone();
                let fast = async_app
                    .background_executor()
                    .spawn(async move {
                        crate::platform::windows::classic_menu::enumerate_classic_labels(
                            &p1_paths, &p1_dir,
                        )
                    })
                    .await;
                let expected_paths = paths.clone();
                let expected_dir = dir.clone();
                weak.update(&mut async_app, |this, cx| {
                    if let Some(
                        crate::ui::components::dialogs::DialogType::ContextMenu {
                            selected_paths: cur_paths,
                            current_dir: cur_dir,
                            classic,
                            ..
                        },
                    ) = this.state.active_dialog.as_mut()
                        && *cur_paths == expected_paths && *cur_dir == expected_dir {
                            *classic = Some(fast);
                            cx.notify();
                        }
                })
                .ok();
                let p2_paths = paths.clone();
                let p2_dir = dir.clone();
                let full = async_app
                    .background_executor()
                    .spawn(async move {
                        crate::platform::windows::classic_menu::enumerate_classic_menu(
                            &p2_paths, &p2_dir,
                        )
                    })
                    .await;
                weak.update(&mut async_app, |this, cx| {
                    if let Some(
                        crate::ui::components::dialogs::DialogType::ContextMenu {
                            selected_paths: cur_paths,
                            current_dir: cur_dir,
                            classic,
                            classic_loading,
                            ..
                        },
                    ) = this.state.active_dialog.as_mut()
                        && *cur_paths == paths && *cur_dir == dir {
                            *classic = Some(full);
                            *classic_loading = false;
                            cx.notify();
                        }
                })
                .ok();
            },
        );
        self.menu_task = Some(task);
        cx.notify();
    }

    /// Set the open path inside nested classic ("Show more options") submenus.
    pub fn set_classic_open(&mut self, path: Vec<usize>, cx: &mut Context<Self>) {
        self.submenu_grace_cancel();
        self.submenu_intent_cancel();
        if let Some(crate::ui::components::dialogs::DialogType::ContextMenu {
            classic_open,
            ..
        }) = self.state.active_dialog.as_mut()
            && *classic_open != path {
                *classic_open = path;
                cx.notify();
            }
    }

    /// Invalidate any pending submenu grace-close (cursor re-entered).
    pub fn submenu_grace_cancel(&mut self) {
        self.submenu_grace_gen += 1;
        self.submenu_grace = None;
    }

    /// Hover-intent switch for top-level flyouts. First open (or re-entry)
    /// is instant; switching from one open flyout to a sibling waits ~200ms
    /// so diagonal travel toward the open panel is not killed by an instant
    /// takeover when the cursor brushes the sibling row.
    pub fn set_open_submenu_intent(
        &mut self,
        kind: crate::ui::components::dialogs::SubmenuKind,
        cx: &mut Context<Self>,
    ) {
        let switching = matches!(
            self.state.active_dialog.as_ref(),
            Some(crate::ui::components::dialogs::DialogType::ContextMenu {
                open_submenu: Some(_),
                ..
            })
        );
        if !switching {
            self.set_open_submenu(Some(kind), cx);
            return;
        }
        let already = matches!(
            self.state.active_dialog.as_ref(),
            Some(crate::ui::components::dialogs::DialogType::ContextMenu {
                open_submenu,
                ..
            }) if *open_submenu == Some(kind)
        );
        if already {
            self.set_open_submenu(Some(kind), cx);
            return;
        }
        self.submenu_intent_gen += 1;
        let intent_gen = self.submenu_intent_gen;
        let mut async_app = cx.to_async();
        let task = cx.spawn(
            move |weak: WeakEntity<Self>, _: &mut AsyncApp| async move {
                async_app
                    .background_executor()
                    .timer(std::time::Duration::from_millis(75))
                    .await;
                weak.update(&mut async_app, |this, cx| {
                    if this.submenu_intent_gen == intent_gen {
                        this.set_open_submenu(Some(kind), cx);
                    }
                })
                .ok();
            },
        );
        self.submenu_intent = Some(task);
    }

    /// Hover-intent switch for nested classic paths. Descending into (or
    /// back out of) the open path is instant; jumping to a diverging sibling
    /// path waits ~200ms for the same diagonal-travel reason as above.
    pub fn set_classic_open_intent(&mut self, path: Vec<usize>, cx: &mut Context<Self>) {
        let open: Vec<usize> = match self.state.active_dialog.as_ref() {
            Some(crate::ui::components::dialogs::DialogType::ContextMenu {
                classic_open,
                ..
            }) => classic_open.clone(),
            _ => Vec::new(),
        };
        let along = path.starts_with(&open) || open.starts_with(&path);
        if open.is_empty() || along {
            self.set_classic_open(path, cx);
            return;
        }
        self.submenu_intent_gen += 1;
        let intent_gen = self.submenu_intent_gen;
        let mut async_app = cx.to_async();
        let task = cx.spawn(
            move |weak: WeakEntity<Self>, _: &mut AsyncApp| async move {
                async_app
                    .background_executor()
                    .timer(std::time::Duration::from_millis(75))
                    .await;
                weak.update(&mut async_app, |this, cx| {
                    if this.submenu_intent_gen == intent_gen {
                        this.set_classic_open(path, cx);
                    }
                })
                .ok();
            },
        );
        self.submenu_intent = Some(task);
    }

    /// Cancel a pending hover-intent switch (panel entered, menu closing).
    pub fn submenu_intent_cancel(&mut self) {
        self.submenu_intent_gen += 1;
        self.submenu_intent = None;
    }

    /// Close the open flyout after a short grace delay so diagonal cursor
    /// travel from a row into its (outside-bounds) flyout panel doesn't kill
    /// it mid-flight. `close` runs on expiry unless invalidated first.
    pub fn submenu_grace_close(
        &mut self,
        close: impl FnOnce(&mut Self, &mut Context<Self>) + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        self.submenu_grace_gen += 1;
        let grace = self.submenu_grace_gen;
        let mut async_app = cx.to_async();
        let task = cx.spawn(
            move |weak: WeakEntity<Self>, _: &mut AsyncApp| async move {
                async_app
                    .background_executor()
                    .timer(std::time::Duration::from_millis(500))
                    .await;
                weak
                    .update(&mut async_app, |this, cx| {
                        if this.submenu_grace_gen == grace {
                            if this.submenu_panel_hovered || this.submenu_row_hovered {
                                return;
                            }
                            close(this, cx);
                        }
                    })
                    .ok();
            },
        );
        self.submenu_grace = Some(task);
    }

    /// Invoke a classic verb, then close the menu. The invoke runs on a
    /// background task (fresh STA query + label guard, never a stale offset).
    pub fn invoke_classic(
        &mut self,
        offset: u32,
        label: String,
        paths: Vec<std::path::PathBuf>,
        dir: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        self.close_dialog(cx);
        let mut async_app = cx.to_async();
        let task = cx.spawn(move |weak: WeakEntity<Self>, _: &mut AsyncApp| async move {
            let res = async_app
                .background_executor()
                .spawn(async move {
                    crate::platform::windows::classic_menu::invoke_classic_verb(
                        &paths, &dir, offset, &label,
                    )
                })
                .await;
            weak.update(&mut async_app, |this, cx| {
                if let Err(e) = res {
                    tracing::warn!("Classic verb invoke failed: {:#}", e);
                    this.push_toast(
                        format!("Shell action failed: {}", e),
                        crate::ui::components::status_center::ToastSeverity::Warning,
                        cx,
                    );
                } else {
                    this.refresh(cx);
                }
            })
            .ok();
        });
        self.menu_task = Some(task);
    }

    /// Create "New Folder" in the current directory (used by the New › flyout).
    pub fn create_new_folder(&mut self, cx: &mut Context<Self>) {
        let current_dir = self
            .state
            .main_view
            .primary_path
            .as_path()
            .to_path_buf();
        let mut folder_name = "New Folder".to_string();
        let mut counter = 1;
        while current_dir.join(&folder_name).exists() {
            folder_name = format!("New Folder ({})", counter);
            counter += 1;
        }
        let new_folder_path = current_dir.join(&folder_name);
        match std::fs::create_dir(&new_folder_path) {
            Ok(_) => {
                tracing::info!("Created folder: {:?}", new_folder_path);
                self.refresh(cx);
            }
            Err(e) => {
                tracing::error!("Failed to create folder {:?}: {}", new_folder_path, e);
            }
        }
        self.close_dialog(cx);
    }

    /// Create "New Text Document.txt" in the current directory (New › flyout).
    pub fn create_new_text_document(&mut self, cx: &mut Context<Self>) {
        let current_dir = self
            .state
            .main_view
            .primary_path
            .as_path()
            .to_path_buf();
        let mut file_name = "New Text Document.txt".to_string();
        let mut counter = 1;
        while current_dir.join(&file_name).exists() {
            file_name = format!("New Text Document ({}).txt", counter);
            counter += 1;
        }
        let new_file_path = current_dir.join(&file_name);
        match std::fs::File::create(&new_file_path) {
            Ok(_) => {
                tracing::info!("Created file: {:?}", new_file_path);
                self.refresh(cx);
            }
            Err(e) => {
                tracing::error!("Failed to create file {:?}: {}", new_file_path, e);
            }
        }
        self.close_dialog(cx);
    }

    /// Dispatch the current selection to a SendTo target (Send to › flyout).
    /// Folders receive a copy of the files; anything else is launched with
    /// the selected paths as arguments (Explorer semantics, simplified).
    pub fn send_to_target(&mut self, target: std::path::PathBuf, cx: &mut Context<Self>) {
        let selected: Vec<std::path::PathBuf> = self
            .state
            .main_view
            .selected_indices
            .iter()
            .filter_map(|&idx| self.state.main_view.items.get(idx))
            .map(|item| item.path.as_path().to_path_buf())
            .collect();
        if target.is_dir() {
            for src in &selected {
                if let Some(name) = src.file_name() {
                    let dest = target.join(name);
                    if src.is_dir() {
                        let _ = copy_dir_recursive(src, &dest);
                    } else {
                        let _ = std::fs::copy(src, &dest);
                    }
                }
            }
            self.close_dialog(cx);
            self.refresh(cx);
        } else if !selected.is_empty() {
            #[cfg(windows)]
            {
                let target_owned = dunce::simplified(&target).to_path_buf();
                let selected_owned: Vec<std::path::PathBuf> = selected
                    .iter()
                    .map(|p| dunce::simplified(p).to_path_buf())
                    .collect();
                std::thread::spawn(move || {
                    use std::os::windows::ffi::OsStrExt;
                    let _com = crate::platform::windows::windows_interop::ComGuard::sta();
                    let verb_w: Vec<u16> = "open".encode_utf16().chain([0]).collect();
                    let file_w: Vec<u16> = target_owned
                        .as_os_str()
                        .encode_wide()
                        .chain([0])
                        .collect();
                    let args: String = selected_owned
                        .iter()
                        .map(|p| format!("\"{}\"", p.to_string_lossy()))
                        .collect::<Vec<_>>()
                        .join(" ");
                    let args_w: Vec<u16> = args.encode_utf16().chain([0]).collect();
                    let mut sei = windows::Win32::UI::Shell::SHELLEXECUTEINFOW::default();
                    sei.cbSize = std::mem::size_of::<windows::Win32::UI::Shell::SHELLEXECUTEINFOW>() as u32;
                    sei.lpVerb = windows::core::PCWSTR(verb_w.as_ptr());
                    sei.lpFile = windows::core::PCWSTR(file_w.as_ptr());
                    sei.lpParameters = windows::core::PCWSTR(args_w.as_ptr());
                    sei.nShow = windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL.0;
                    unsafe {
                        let _ = windows::Win32::UI::Shell::ShellExecuteExW(&mut sei);
                    }
                });
            }
            self.close_dialog(cx);
        } else {
            self.close_dialog(cx);
        }
    }

    /// Show the column visibility toggle menu (right-click on column header)
    pub fn show_column_visibility_menu(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        self.state.active_dialog =
            Some(crate::ui::components::dialogs::DialogType::ColumnVisibilityMenu { position });
        cx.notify();
    }

    /// Toggle a column's visibility
    pub fn toggle_column_visibility(&mut self, column: String, cx: &mut Context<Self>) {
        match column.as_str() {
            "Date Modified" => {
                self.state.main_view.column_visibility.date =
                    !self.state.main_view.column_visibility.date;
            }
            "Type" => {
                self.state.main_view.column_visibility.type_col =
                    !self.state.main_view.column_visibility.type_col;
            }
            "Size" => {
                self.state.main_view.column_visibility.size =
                    !self.state.main_view.column_visibility.size;
            }
            _ => {}
        }
        cx.notify();
    }

    pub fn enter_compact_overlay(&mut self, cx: &mut Context<Self>) {
        tracing::info!("Entering compact overlay mode");
        let current_mode = if self.state.is_fullscreen {
            crate::ui::components::compact_overlay::WindowMode::Fullscreen
        } else {
            crate::ui::components::compact_overlay::WindowMode::Normal
        };
        self.state.compact_overlay.enter(current_mode);
        // Compact mode hides sidebar for minimal UI
        self.state.sidebar_visible = false;
        cx.notify();
    }

    pub fn exit_compact_overlay(&mut self, cx: &mut Context<Self>) {
        tracing::info!("Exiting compact overlay mode");
        if let Some(_mode) = self.state.compact_overlay.exit() {
            self.state.sidebar_visible = true;
        }
        cx.notify();
    }

    pub fn set_theme(&mut self, theme: String, cx: &mut Context<Self>) {
        let settings = self.state.settings.clone();
        settings.update(cx, move |s, _cx| {
            s.config.appearance.theme = theme;
            crate::ui::constants::ThemePalette::apply_from_appearance(&s.config.appearance);
            let _ = s.config.save();
        });
        cx.notify();
    }

    pub fn reorder_tab(&mut self, from_idx: usize, to_idx: usize, cx: &mut Context<Self>) {
        self.state.navigation.update(cx, |nav, _cx| {
            nav.tabs.reorder_tab(from_idx, to_idx);
        });
        self.save_session(cx);
        cx.notify();
    }

    /// Cycle Details -> List -> Cards -> Grid -> Columns -> Tree (toolbar View button).
    pub fn cycle_view_mode(&mut self, cx: &mut Context<Self>) {
        use crate::config::config::ViewMode as VM;
        let next = match self.state.main_view.view_mode {
            VM::Details => VM::List,
            VM::List => VM::Cards,
            VM::Cards => VM::Grid,
            VM::Grid => VM::Columns,
            VM::Columns => VM::Tree,
            VM::Tree => VM::Details,
        };
        self.set_view_mode(next, cx);
    }

    pub fn set_view_mode(&mut self, mode: ViewMode, cx: &mut Context<Self>) {
        let old_mode = self.state.main_view.view_mode;
        let current_zoom = self.state.main_view.zoom_level;
        let new_zoom = self.state.navigation.update(cx, |nav, _cx| {
            let tab = nav.tabs.active_tab_mut();
            // Save the old mode's zoom level
            tab.per_view_zoom_levels.insert(old_mode, current_zoom);
            // Switch to the new view mode
            tab.view_mode = mode;
            // Restore the new mode's saved zoom, or keep current zoom as default
            let mode_zoom = tab
                .per_view_zoom_levels
                .get(&mode)
                .copied()
                .unwrap_or(current_zoom);
            tab.zoom_level = mode_zoom;
            mode_zoom
        });
        self.state.main_view.view_mode = mode;
        self.state.main_view.zoom_level = new_zoom;
        self.state.secondary_view.view_mode = mode;
        self.state.secondary_view.zoom_level = new_zoom;
        if old_mode != mode {
            self.state.main_view.nav_entrance_progress = 0.0;
            self.state.secondary_view.nav_entrance_progress = 0.0;
        }

        if matches!(mode, ViewMode::Tree) {
            self.state.main_view.enter_tree_mode();
            self.state.secondary_view.enter_tree_mode();
        } else if matches!(old_mode, ViewMode::Tree) {
            self.state.main_view.exit_tree_mode();
            self.state.secondary_view.exit_tree_mode();
        }
        let main_sync = self.state.main_view.items.clone();
        let sec_sync = self.state.secondary_view.items.clone();
        self.state.file_items.update(cx, |m, _| m.items = main_sync);
        self.state.secondary_file_items.update(cx, |m, _| m.items = sec_sync);

        if let Some(crate::ui::components::dialogs::DialogType::ZoomSlider {
            ref mut current_zoom,
            ref mut current_mode,
            ..
        }) = self.state.active_dialog
        {
            *current_zoom = new_zoom;
            *current_mode = mode;
        }

        // Save last used view mode (always) + per-directory preferences if lock is enabled
        let path = self.state.main_view.primary_path.clone();
        let zoom_level = self.state.main_view.zoom_level;
        let view_lock = self.state.main_view.view_lock_enabled;
        let settings = self.state.settings.clone();
        settings.update(cx, move |s, _cx| {
            // Always persist as the global "last used" view mode
            s.config.view.last_view_mode = mode;
            s.config.view.last_zoom_level = zoom_level;

            // Save to per-directory preferences if lock is enabled
            if view_lock {
                let mut prefs = s.config.get_folder_preferences(&path);
                prefs.view_mode = mode;
                prefs.zoom_level = zoom_level;
                prefs.view_locked = true;
                s.config.set_folder_preferences(&path, prefs);
            }
            let _ = s.config.save();
        });

        // Persist session so per-tab view mode and zoom are saved
        self.save_session(cx);

        cx.notify();
    }

    /// Expand or collapse a directory node in main-view Tree Mode without blocking the UI thread.
    pub fn toggle_tree_folder(
        &mut self,
        pane_focus: crate::core::navigation_manager::PaneFocus,
        folder_path: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        let (was_expanded, has_cache, gen_token) = {
            let view = self.state.pane_view_mut(pane_focus);
            if !matches!(view.view_mode, ViewMode::Tree) {
                return;
            }
            if view.tree_expanded_paths.remove(&folder_path) {
                view.tree_loading_paths.remove(&folder_path);
                view.rebuild_tree_items();
                let updated = view.items.clone();
                self.state.pane_file_items(pane_focus).update(cx, |m, _| m.items = updated);
                cx.notify();
                return;
            }
            view.tree_expanded_paths.insert(folder_path.clone());
            if view.tree_children_cache.contains_key(&folder_path) {
                view.rebuild_tree_items();
                let updated = view.items.clone();
                self.state.pane_file_items(pane_focus).update(cx, |m, _| m.items = updated);
                cx.notify();
                return;
            }
            view.tree_loading_paths.insert(folder_path.clone());
            (false, false, view.tree_load_generation)
        };
        let _ = (was_expanded, has_cache);

        let mut async_cx = cx.to_async();
        let this_weak = cx.weak_entity();
        let folder_clone = folder_path.clone();

        cx.foreground_executor()
            .spawn(async move {
                let children: Vec<crate::domain::metadata::FileItem> = async_cx
                    .background_executor()
                    .spawn(async move {
                        if let Some((arch_path, inner_dir)) =
                            crate::storage::archive_service::ArchiveService::split_archive_path(
                                &folder_clone,
                            )
                        {
                            return crate::storage::archive_service::ArchiveService::list_virtual_directory(
                                &arch_path,
                                &inner_dir,
                            )
                            .unwrap_or_default();
                        }

                        let mut list = Vec::new();
                        let Ok(rd) = std::fs::read_dir(&folder_clone) else {
                            return list;
                        };
                        for entry in rd.filter_map(|e| e.ok()) {
                            let ep = entry.path();
                            let name = entry.file_name().to_string_lossy().into_owned();
                            let meta = entry.metadata().ok();
                            let is_dir = meta
                                .as_ref()
                                .map(|m| m.is_dir())
                                .unwrap_or_else(|| {
                                    entry.file_type().map(|t| t.is_dir()).unwrap_or(false)
                                });
                            let size = if is_dir {
                                crate::storage::folder_size::peek_cached_size(&ep).unwrap_or(0)
                            } else {
                                meta.as_ref().map(|m| m.len()).unwrap_or(0)
                            };
                            let modified = meta.as_ref().and_then(|m| m.modified().ok());
                            let created = meta.as_ref().and_then(|m| m.created().ok());
                            #[cfg(windows)]
                            let (is_hidden, is_system) = {
                                use std::os::windows::fs::MetadataExt;
                                let attrs = meta.as_ref().map(|m| m.file_attributes()).unwrap_or(0);
                                ((attrs & 0x2) != 0 || name.starts_with('.'), (attrs & 0x4) != 0)
                            };
                            #[cfg(not(windows))]
                            let (is_hidden, is_system) = (name.starts_with('.'), false);

                            list.push(crate::domain::metadata::FileItem {
                                name,
                                path: FilesPath::new(ep),
                                file_type: if is_dir {
                                    crate::storage::storage::FileType::Directory
                                } else {
                                    crate::storage::storage::FileType::File
                                },
                                size,
                                is_hidden,
                                is_system,
                                modified,
                                created,
                                tags: Vec::new(),
                                cloud_status: Default::default(),
                            });
                        }
                        list
                    })
                    .await;

                let _ = this_weak.update(&mut async_cx, |this, cx| {
                    let view = this.state.pane_view_mut(pane_focus);
                    view.tree_loading_paths.remove(&folder_path);
                    if view.tree_load_generation != gen_token {
                        return;
                    }
                    view.tree_children_cache.insert(folder_path.clone(), children);
                    if matches!(view.view_mode, ViewMode::Tree) {
                        view.rebuild_tree_items();
                        let updated = view.items.clone();
                        this.state
                            .pane_file_items(pane_focus)
                            .update(cx, |m, _| m.items = updated);
                        this.sync_pane_icon_paths();
                    }
                    cx.notify();
                });
            })
            .detach();
        cx.notify();
    }

    pub fn set_settings_tab(&mut self, tab: SettingsTab, cx: &mut Context<Self>) {
        self.state.active_settings_tab = tab;
        if matches!(tab, SettingsTab::Advanced | SettingsTab::DevTools) {
            self.refresh_thumbnail_disk_stats(cx);
        }
        cx.notify();
    }

    pub fn restore_recycle_bin_item(&mut self, index: usize, cx: &mut Context<Self>) {
        let pane = self.state.active_pane_focus();
        if let Some(item) = self.state.pane_view(pane).recycle_bin_items.get(index) {
            let orig_path_str = item.original_path.clone();
            let item_name = item.name.clone();
            let path = std::path::PathBuf::from(&orig_path_str);
            let service = RecycleBinService::new();
            let progress_engine = self.state.progress_engine.clone();
            let mut async_cx = cx.to_async();
            let this_weak = cx.weak_entity();
            cx.foreground_executor()
                .spawn(async move {
                    let job_id = progress_engine
                        .start_job_with_meta(
                            format!("Restore {}", item_name),
                            crate::core::progress::OpKind::Other,
                            None,
                            1,
                        )
                        .await;
                    let res = async_cx
                        .background_executor()
                        .spawn(async move { service.restore_item(&path).await })
                        .await;
                    match &res {
                        Ok(_) => progress_engine.complete_job(job_id).await,
                        Err(e) => progress_engine.fail_job(job_id, e.to_string()).await,
                    }
                    this_weak
                        .update(&mut async_cx, |this, cx| {
                            if res.is_ok() {
                                let view = this.state.pane_view_mut(pane);
                                view.recycle_bin_items
                                    .retain(|it| it.original_path != orig_path_str);
                                view.selected_indices
                                    .retain(|&i| i < view.recycle_bin_items.len());
                            }
                            cx.notify();
                        })
                        .ok();
                })
                .detach();
        }
    }

    pub fn empty_recycle_bin(&mut self, cx: &mut Context<Self>) {
        let pane = self.state.active_pane_focus();
        let count = self.state.pane_view(pane).recycle_bin_items.len().max(1) as u64;
        let service = RecycleBinService::new();
        let progress_engine = self.state.progress_engine.clone();
        let mut async_cx = cx.to_async();
        let this_weak = cx.weak_entity();
        cx.foreground_executor()
            .spawn(async move {
                let job_id = progress_engine
                    .start_job_with_meta(
                        "Empty Recycle Bin".to_string(),
                        crate::core::progress::OpKind::Delete,
                        None,
                        count,
                    )
                    .await;
                let res = async_cx
                    .background_executor()
                    .spawn(async move { service.empty().await })
                    .await;
                match &res {
                    Ok(_) => progress_engine.complete_job(job_id).await,
                    Err(e) => progress_engine.fail_job(job_id, e.to_string()).await,
                }
                this_weak
                    .update(&mut async_cx, |this, cx| {
                        if res.is_ok() {
                            let view = this.state.pane_view_mut(pane);
                            view.recycle_bin_items.clear();
                            view.selected_indices.clear();
                        }
                        cx.notify();
                    })
                    .ok();
            })
            .detach();
    }

    pub fn restore_all_recycle_bin(&mut self, cx: &mut Context<Self>) {
        let pane = self.state.active_pane_focus();
        let count = self.state.pane_view(pane).recycle_bin_items.len().max(1) as u64;
        let service = RecycleBinService::new();
        let progress_engine = self.state.progress_engine.clone();
        let mut async_cx = cx.to_async();
        let this_weak = cx.weak_entity();
        cx.foreground_executor()
            .spawn(async move {
                let job_id = progress_engine
                    .start_job_with_meta(
                        "Restore all Recycle Bin items".to_string(),
                        crate::core::progress::OpKind::Other,
                        None,
                        count,
                    )
                    .await;
                let res = async_cx
                    .background_executor()
                    .spawn(async move { service.restore_all().await })
                    .await;
                match &res {
                    Ok(_) => progress_engine.complete_job(job_id).await,
                    Err(e) => progress_engine.fail_job(job_id, e.to_string()).await,
                }
                this_weak
                    .update(&mut async_cx, |this, cx| {
                        if res.is_ok() {
                            let view = this.state.pane_view_mut(pane);
                            view.recycle_bin_items.clear();
                            view.selected_indices.clear();
                        }
                        cx.notify();
                    })
                    .ok();
            })
            .detach();
    }

    pub fn delete_recycle_bin_item(&mut self, index: usize, cx: &mut Context<Self>) {
        let pane = self.state.active_pane_focus();
        if let Some(item) = self.state.pane_view(pane).recycle_bin_items.get(index) {
            let orig_path_str = item.original_path.clone();
            let item_name = item.name.clone();
            let path = std::path::PathBuf::from(&orig_path_str);
            let service = RecycleBinService::new();
            let progress_engine = self.state.progress_engine.clone();
            let mut async_cx = cx.to_async();
            let this_weak = cx.weak_entity();
            cx.foreground_executor()
                .spawn(async move {
                    let job_id = progress_engine
                        .start_job_with_meta(
                            format!("Delete {} from Recycle Bin", item_name),
                            crate::core::progress::OpKind::Delete,
                            None,
                            1,
                        )
                        .await;
                    let res = async_cx
                        .background_executor()
                        .spawn(async move { service.delete_item(&path).await })
                        .await;
                    match &res {
                        Ok(_) => progress_engine.complete_job(job_id).await,
                        Err(e) => progress_engine.fail_job(job_id, e.to_string()).await,
                    }
                    this_weak
                        .update(&mut async_cx, |this, cx| {
                            if res.is_ok() {
                                let view = this.state.pane_view_mut(pane);
                                view.recycle_bin_items
                                    .retain(|it| it.original_path != orig_path_str);
                                view.selected_indices
                                    .retain(|&i| i < view.recycle_bin_items.len());
                            }
                            cx.notify();
                        })
                        .ok();
                })
                .detach();
        }
    }

    pub fn restore_selected_recycle_bin(&mut self, cx: &mut Context<Self>) {
        let pane = self.state.active_pane_focus();
        let view = self.state.pane_view(pane);
        let paths: Vec<String> = view
            .selected_indices
            .iter()
            .filter_map(|&idx| view.recycle_bin_items.get(idx).map(|it| it.original_path.clone()))
            .collect();
        if paths.is_empty() {
            return;
        }

        let total = paths.len() as u64;
        let service = RecycleBinService::new();
        let progress_engine = self.state.progress_engine.clone();
        let mut async_cx = cx.to_async();
        let this_weak = cx.weak_entity();
        cx.foreground_executor()
            .spawn(async move {
                let job_id = progress_engine
                    .start_job_with_meta(
                        format!("Restore {} Recycle Bin item(s)", total),
                        crate::core::progress::OpKind::Other,
                        None,
                        total,
                    )
                    .await;
                let pe_bg = progress_engine.clone();
                let (succeeded, failed) = async_cx
                    .background_executor()
                    .spawn(async move {
                        let mut ok_paths = std::collections::HashSet::new();
                        let mut errs = 0usize;
                        for (idx, p_str) in paths.into_iter().enumerate() {
                            if pe_bg
                                .cancel_flag(job_id)
                                .load(std::sync::atomic::Ordering::SeqCst)
                            {
                                break;
                            }
                            let p = std::path::PathBuf::from(&p_str);
                            let name = p
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_default();
                            crate::core::transfer::io_handle().block_on(pe_bg.report_with_items(
                                job_id,
                                idx as u64,
                                total,
                                idx as u64,
                                total,
                                &name,
                            ));
                            if service.restore_item(&p).await.is_ok() {
                                ok_paths.insert(p_str);
                            } else {
                                errs += 1;
                            }
                        }
                        (ok_paths, errs)
                    })
                    .await;
                if failed > 0 {
                    progress_engine
                        .fail_job(job_id, format!("Failed to restore {} item(s)", failed))
                        .await;
                } else {
                    progress_engine.complete_job(job_id).await;
                }
                this_weak
                    .update(&mut async_cx, |this, cx| {
                        let view = this.state.pane_view_mut(pane);
                        if !succeeded.is_empty() {
                            view.recycle_bin_items
                                .retain(|it| !succeeded.contains(&it.original_path));
                        }
                        view.selected_indices.clear();
                        cx.notify();
                    })
                    .ok();
            })
            .detach();
    }

    pub fn delete_selected_recycle_bin(&mut self, cx: &mut Context<Self>) {
        let pane = self.state.active_pane_focus();
        let view = self.state.pane_view(pane);
        let paths: Vec<String> = view
            .selected_indices
            .iter()
            .filter_map(|&idx| view.recycle_bin_items.get(idx).map(|it| it.original_path.clone()))
            .collect();
        if paths.is_empty() {
            return;
        }

        let total = paths.len() as u64;
        let service = RecycleBinService::new();
        let progress_engine = self.state.progress_engine.clone();
        let mut async_cx = cx.to_async();
        let this_weak = cx.weak_entity();
        cx.foreground_executor()
            .spawn(async move {
                let job_id = progress_engine
                    .start_job_with_meta(
                        format!("Delete {} Recycle Bin item(s)", total),
                        crate::core::progress::OpKind::Delete,
                        None,
                        total,
                    )
                    .await;
                let pe_bg = progress_engine.clone();
                let (succeeded, failed) = async_cx
                    .background_executor()
                    .spawn(async move {
                        let mut ok_paths = std::collections::HashSet::new();
                        let mut errs = 0usize;
                        for (idx, p_str) in paths.into_iter().enumerate() {
                            if pe_bg
                                .cancel_flag(job_id)
                                .load(std::sync::atomic::Ordering::SeqCst)
                            {
                                break;
                            }
                            let p = std::path::PathBuf::from(&p_str);
                            let name = p
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_default();
                            crate::core::transfer::io_handle().block_on(pe_bg.report_with_items(
                                job_id,
                                idx as u64,
                                total,
                                idx as u64,
                                total,
                                &name,
                            ));
                            if service.delete_item(&p).await.is_ok() {
                                ok_paths.insert(p_str);
                            } else {
                                errs += 1;
                            }
                        }
                        (ok_paths, errs)
                    })
                    .await;
                if failed > 0 {
                    progress_engine
                        .fail_job(job_id, format!("Failed to delete {} item(s)", failed))
                        .await;
                } else {
                    progress_engine.complete_job(job_id).await;
                }
                this_weak
                    .update(&mut async_cx, |this, cx| {
                        let view = this.state.pane_view_mut(pane);
                        if !succeeded.is_empty() {
                            view.recycle_bin_items
                                .retain(|it| !succeeded.contains(&it.original_path));
                        }
                        view.selected_indices.clear();
                        cx.notify();
                    })
                    .ok();
            })
            .detach();
    }

    pub fn set_string_setting(&mut self, key: &str, value: String, cx: &mut Context<Self>) {
        let mut new_pane_layout: Option<String> = None;
        let mut new_sort_priority: Option<String> = None;
        let mut new_locale: Option<String> = None;
        let mut new_render_backend: Option<String> = None;
        let settings = self.state.settings.clone();
        settings.update(cx, |s, _cx| {
            match key {
                "locale" => {
                    s.config.preferences.locale = value.clone();
                    new_locale = Some(value);
                }
                "startup_mode" => s.config.session.startup_mode = value,
                "date_format" => {
                    crate::ui::views::helpers::set_date_format_mode(&value);
                    s.config.preferences.date_format = value;
                }
                "size_unit_format" => {
                    crate::ui::components::status_bar::set_size_unit_mode(&value);
                    s.config.preferences.size_unit_format = value;
                }
                "status_center_visibility" => {
                    s.config.appearance.status_center_visibility = value
                }
                "delete_confirmation_policy" => {
                    s.config.preferences.confirm_delete = value != "never";
                    s.config.preferences.delete_confirmation_policy = value;
                }
                "theme_preset" => {
                    s.config.appearance.theme_preset = value;
                    crate::ui::constants::ThemePalette::apply_from_appearance(&s.config.appearance);
                }
                "render_backend" => {
                    s.config.experimental.render_backend = value.clone();
                    new_render_backend = Some(value);
                }
                "sort_priority" => {
                    s.config.view.folder_on_top = value == "folders_first";
                    s.config.view.sort_priority = value.clone();
                    new_sort_priority = Some(value);
                }
                "group_by_date_unit" => s.config.view.group_by_date_unit = value,
                "pane_layout" => {
                    new_pane_layout = Some(value);
                }
                "mouse4_action" => s.config.actions.mouse4_action = value,
                "mouse5_action" => s.config.actions.mouse5_action = value,
                "middle_click_folder_action" => {
                    s.config.actions.middle_click_folder_action = value
                }
                "middle_click_tab_action" => s.config.actions.middle_click_tab_action = value,
                "ctrl_click_folder_action" => s.config.actions.ctrl_click_folder_action = value,
                "double_click_empty_action" => {
                    s.config.actions.double_click_empty_space_go_up = value == "navigate_up";
                    s.config.actions.double_click_empty_action = value;
                }
                "ctrl_wheel_action" => s.config.actions.ctrl_wheel_action = value,
                "shift_wheel_action" => s.config.actions.shift_wheel_action = value,
                "open_in_ide_visibility" => s.config.devtools.open_in_ide_visibility = value,
                "default_ide_name" => s.config.devtools.ide_name = value,
                "default_ide_path" => s.config.devtools.ide_path = value,
                _ => {}
            }
            let _ = s.config.save();
        });

        if let Some(loc_code) = new_locale {
            self.state.localization.update(cx, |loc, _| {
                loc.set_language(&loc_code);
            });
        }

        if let Some(backend) = new_render_backend {
            if let Err(e) =
                crate::platform::windows::gpu_preference_service::apply_render_backend(&backend)
            {
                self.push_toast(
                    format!("Failed to apply GPU preference: {}", e),
                    crate::ui::components::status_center::ToastSeverity::Warning,
                    cx,
                );
            } else {
                self.push_toast(
                    format!(
                        "Render backend set to {}. Restart app to switch GPU adapter.",
                        backend.to_uppercase()
                    ),
                    crate::ui::components::status_center::ToastSeverity::Info,
                    cx,
                );
            }
        }

        if let Some(layout_str) = new_pane_layout {
            use crate::core::navigation_manager::PaneLayout;
            use crate::ui::views::main_view::{DualPaneSplit, PaneType};
            let layout = match layout_str.as_str() {
                "vertical" => PaneLayout::DualVertical,
                "horizontal" => PaneLayout::DualHorizontal,
                _ => PaneLayout::Single,
            };
            self.state.navigation.update(cx, |nav, _cx| {
                nav.pane_layout = layout;
            });
            match layout {
                PaneLayout::Single => {
                    self.state.main_view.pane_type = PaneType::Single;
                }
                PaneLayout::DualHorizontal | PaneLayout::Horizontal => {
                    self.state.main_view.pane_type = PaneType::Dual;
                    self.state.main_view.dual_pane_split = DualPaneSplit::Horizontal;
                }
                PaneLayout::DualVertical | PaneLayout::Vertical => {
                    self.state.main_view.pane_type = PaneType::Dual;
                    self.state.main_view.dual_pane_split = DualPaneSplit::Vertical;
                }
            }
            if self.state.main_view.pane_type == PaneType::Dual {
                self.sync_secondary_pane_on_split(cx);
            }
        }

        if let Some(prio) = new_sort_priority {
            let ff = prio == "folders_first";
            let files_first = prio == "files_first";
            self.state.main_view.sort.folders_first = ff;
            self.state.main_view.sort.files_first = files_first;
            self.state.main_view.apply_sort();
            self.state.main_view.bump_items_revision();
            self.state.secondary_view.sort.folders_first = ff;
            self.state.secondary_view.sort.files_first = files_first;
            self.state.secondary_view.apply_sort();
            self.state.secondary_view.bump_items_revision();
            self.sync_pane_selection_model(crate::core::navigation_manager::PaneFocus::Primary, cx);
            self.sync_pane_selection_model(crate::core::navigation_manager::PaneFocus::Secondary, cx);
        }

        cx.notify();
    }

    /// Cycle through the 3 folder/file sort placement states for the active pane:
    /// `"folders_first"` -> `"files_first"` -> `"together"` -> `"folders_first"`.
    pub fn cycle_sort_priority(&mut self, cx: &mut Context<Self>) {
        let pane_focus = self.state.active_pane_focus();
        let active_path = {
            let view = self.state.pane_view_mut(pane_focus);
            let (next_folders, next_files) = if view.sort.folders_first {
                (false, true)
            } else if view.sort.files_first {
                (false, false)
            } else {
                (true, false)
            };
            view.sort.folders_first = next_folders;
            view.sort.files_first = next_files;
            view.bump_items_revision();
            view.primary_path.clone()
        };
        let other_pane = if pane_focus == crate::core::navigation_manager::PaneFocus::Primary {
            crate::core::navigation_manager::PaneFocus::Secondary
        } else {
            crate::core::navigation_manager::PaneFocus::Primary
        };
        if self.state.pane_view(other_pane).primary_path == active_path {
            let src_sort = self.state.pane_view(pane_focus).sort.clone();
            let other = self.state.pane_view_mut(other_pane);
            other.sort = src_sort;
            other.bump_items_revision();
        }
        self.sync_pane_selection_model(pane_focus, cx);
        self.persist_active_folder_preferences(pane_focus, cx);
        cx.notify();
    }

    pub fn set_backdrop_material(&mut self, material: String, cx: &mut Context<Self>) {
        let settings = self.state.settings.clone();
        settings.update(cx, move |s, _cx| {
            match material.to_ascii_lowercase().as_str() {
                "mica_alt" | "micaalt" => {
                    s.config.appearance.mica_enabled = true;
                    s.config.appearance.mica_alt = true;
                    s.config.appearance.transparent_window = false;
                }
                "mica" => {
                    s.config.appearance.mica_enabled = true;
                    s.config.appearance.mica_alt = false;
                    s.config.appearance.transparent_window = false;
                }
                "acrylic" | "transparent" => {
                    s.config.appearance.mica_enabled = true;
                    s.config.appearance.mica_alt = false;
                    s.config.appearance.transparent_window = false;
                }
                _ => {
                    s.config.appearance.mica_enabled = false;
                    s.config.appearance.mica_alt = false;
                    s.config.appearance.transparent_window = false;
                }
            }
            s.config.appearance.backdrop_material = material;
            crate::ui::constants::ThemePalette::apply_from_appearance(&s.config.appearance);
            let _ = s.config.save();
        });
        cx.notify();
    }

    pub fn set_mica_tint_strength(&mut self, strength: f32, cx: &mut Context<Self>) {
        let settings = self.state.settings.clone();
        settings.update(cx, move |s, _cx| {
            s.config.appearance.mica_tint_strength = strength.clamp(0.0, 1.0);
            crate::ui::constants::ThemePalette::apply_from_appearance(&s.config.appearance);
            let _ = s.config.save();
        });
        cx.notify();
    }

    pub fn set_custom_theme_color(
        &mut self,
        slot: &str,
        hex: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let slot_owned = slot.to_string();
        let settings = self.state.settings.clone();
        settings.update(cx, move |s, _cx| {
            match slot_owned.as_str() {
                "accent" => s.config.appearance.custom_accent_hex = hex,
                "surface" => s.config.appearance.custom_surface_hex = hex,
                "sidebar" => s.config.appearance.custom_sidebar_hex = hex,
                _ => {}
            }
            if s.config.appearance.custom_accent_hex.is_some()
                || s.config.appearance.custom_surface_hex.is_some()
                || s.config.appearance.custom_sidebar_hex.is_some()
            {
                s.config.appearance.theme_preset = "Custom".to_string();
            }
            crate::ui::constants::ThemePalette::apply_from_appearance(&s.config.appearance);
            let _ = s.config.save();
        });
        cx.notify();
    }

    pub fn set_card_border_opacity(&mut self, opacity: f32, cx: &mut Context<Self>) {
        let settings = self.state.settings.clone();
        settings.update(cx, move |s, _cx| {
            s.config.appearance.card_border_opacity = opacity.clamp(0.0, 0.25);
            crate::ui::constants::ThemePalette::apply_from_appearance(&s.config.appearance);
            let _ = s.config.save();
        });
        cx.notify();
    }

    pub fn add_startup_page(&mut self, path: String, cx: &mut Context<Self>) {
        if path.trim().is_empty() {
            return;
        }
        let settings = self.state.settings.clone();
        settings.update(cx, move |s, _cx| {
            if !s.config.session.startup_pages.contains(&path) {
                s.config.session.startup_pages.push(path);
                let _ = s.config.save();
            }
        });
        cx.notify();
    }

    pub fn open_keybinding_recorder(
        &mut self,
        action: crate::core::action_registry::ActionKind,
        is_add_mode: bool,
        cx: &mut Context<Self>,
    ) {
        let current = self.state.action_registry.get_key(action).cloned();
        self.state.settings_ui.recorder = Some(crate::ui::components::dialogs::KeyBindingRecorderState {
            action,
            is_add_mode,
            recorded_combo: current,
            conflict_action: None,
            validation_error: None,
        });
        cx.notify();
    }

    pub fn record_candidate_binding(
        &mut self,
        combo: crate::core::action_registry::KeyCombination,
        cx: &mut Context<Self>,
    ) {
        if let Some(ref mut rec) = self.state.settings_ui.recorder {
            let conflict = self
                .state
                .action_registry
                .find_conflict(&combo, Some(rec.action));
            rec.recorded_combo = Some(combo);
            rec.conflict_action = conflict;
            rec.validation_error = None;
            cx.notify();
        }
    }

    pub fn commit_keybinding_recorder(&mut self, cx: &mut Context<Self>) {
        if let Some(rec) = self.state.settings_ui.recorder.take() {
            if let Some(combo) = rec.recorded_combo
                && !combo.is_empty() {
                    self.state.action_registry.rebind(rec.action, combo);
                    self.persist_action_bindings(cx);
                }
            cx.notify();
        }
    }

    pub fn reset_single_action_binding(
        &mut self,
        action: crate::core::action_registry::ActionKind,
        cx: &mut Context<Self>,
    ) {
        if let Some(default_combo) = crate::core::action_registry::ActionRegistry::default_binding(action) {
            self.state.action_registry.rebind(action, default_combo);
        } else {
            self.state.action_registry.unbind(action);
        }
        self.persist_action_bindings(cx);
        cx.notify();
    }

    pub fn reset_all_action_bindings(&mut self, cx: &mut Context<Self>) {
        self.state.action_registry = crate::core::action_registry::ActionRegistry::new();
        self.state.settings_ui.recorder = None;
        self.persist_action_bindings(cx);
        cx.notify();
    }

    pub fn unbind_action(
        &mut self,
        action: crate::core::action_registry::ActionKind,
        cx: &mut Context<Self>,
    ) {
        self.state.action_registry.unbind(action);
        if let Some(ref rec) = self.state.settings_ui.recorder
            && rec.action == action {
                self.state.settings_ui.recorder = None;
            }
        self.persist_action_bindings(cx);
        cx.notify();
    }

    pub(crate) fn persist_action_bindings(&mut self, cx: &mut Context<Self>) {
        let mut map = std::collections::HashMap::new();
        for (action, combo) in self.state.action_registry.iter() {
            map.insert(format!("{:?}", action), combo.to_string());
        }
        let reg_clone = self.state.action_registry.clone();
        let settings = self.state.settings.clone();
        settings.update(cx, move |s, _cx| {
            s.config.keybindings.bindings = map;
            s.config.action_bindings = Some(reg_clone);
            let _ = s.config.save();
        });
    }

    pub fn refresh_home_tags_cache(&mut self, cx: &mut Context<Self>) {
        let defined_tags = self.state.settings.read(cx).config.tag_definitions.clone();
        let tag_service = self.state.tag_service.clone();
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            let db_counts: std::collections::HashMap<String, i64> = tag_service
                .get_all_tags()
                .unwrap_or_default()
                .into_iter()
                .collect();
            let mut merged: Vec<(String, String, i64)> = Vec::new();
            for def in &defined_tags {
                let count = db_counts.get(&def.name).copied().unwrap_or(0);
                merged.push((def.name.clone(), def.color.clone(), count));
            }
            for (tag_name, count) in db_counts {
                if !merged
                    .iter()
                    .any(|(n, _, _)| n.eq_ignore_ascii_case(&tag_name))
                {
                    merged.push((tag_name, "#0078D4".to_string(), count));
                }
            }
            merged
        });
        cx.foreground_executor()
            .spawn(async move {
                let merged = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    this.state.main_view.home_tags_cache = merged.clone();
                    this.state.secondary_view.home_tags_cache = merged;
                    cx.notify();
                });
            })
            .detach();
    }

    pub fn commit_create_tag(&mut self, cx: &mut Context<Self>) {
        self.state.settings_ui.sync_from_inputs();
        let name = self.state.settings_ui.new_tag_name.trim().to_string();
        let color = self.state.settings_ui.new_tag_color.clone();
        if name.is_empty() {
            return;
        }
        let settings = self.state.settings.clone();
        settings.update(cx, move |s, _cx| {
            if !s
                .config
                .tag_definitions
                .iter()
                .any(|t| t.name.eq_ignore_ascii_case(&name))
            {
                s.config.tag_definitions.push(crate::config::config::TagDefinition {
                    id: format!("tag_{}", s.config.tag_definitions.len() + 1),
                    name,
                    color,
                });
                let _ = s.config.save();
            }
        });
        self.state.settings_ui.new_tag_name.clear();
        self.state.settings_ui.new_tag_input.clear();
        self.state.settings_ui.is_creating_tag = false;
        self.refresh_home_tags_cache(cx);
        cx.notify();
    }

    pub fn update_tag_color(&mut self, tag_name: String, color: String, cx: &mut Context<Self>) {
        let settings = self.state.settings.clone();
        settings.update(cx, move |s, _cx| {
            if let Some(t) = s
                .config
                .tag_definitions
                .iter_mut()
                .find(|t| t.name.eq_ignore_ascii_case(&tag_name))
            {
                t.color = color;
                let _ = s.config.save();
            }
        });
        self.refresh_home_tags_cache(cx);
        cx.notify();
    }

    pub fn delete_tag_definition(&mut self, tag_name: String, cx: &mut Context<Self>) {
        let _ = self.state.tag_service.delete_tag(&tag_name);
        let settings = self.state.settings.clone();
        settings.update(cx, move |s, _cx| {
            s.config
                .tag_definitions
                .retain(|t| !t.name.eq_ignore_ascii_case(&tag_name));
            let _ = s.config.save();
        });
        self.sync_directory_tags(cx);
        self.refresh_home_tags_cache(cx);
        cx.notify();
    }

    pub fn clear_thumbnail_cache(&mut self, cx: &mut Context<Self>) {
        if let Ok(mut cache) = self.state.icon_cache.lock() {
            cache.clear();
        }
        self.state.main_view.icon_paths.clear();
        self.state.secondary_view.icon_paths.clear();
        let cache_dir = crate::app_state::icons_cache_dir();
        let _ = std::fs::remove_dir_all(&cache_dir);
        let _ = std::fs::create_dir_all(&cache_dir);
        self.state.settings_ui.disk_thumb_count = 0;
        self.state.settings_ui.disk_thumb_bytes = 0;
        self.state.status_center.push_notification(
            "Thumbnail Cache Cleared".to_string(),
            "All cached thumbnails and icons have been removed.".to_string(),
            crate::ui::components::status_center::ToastSeverity::Success,
            None,
        );
        cx.notify();
    }

    pub fn export_settings_backup(&mut self, cx: &mut Context<Self>) {
        let backup_path = dirs::download_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| std::path::PathBuf::from("."))
            .join("files-rs-settings-backup.json");
        let cfg = self.state.settings.read(cx).config.clone();
        if let Ok(json) = serde_json::to_string_pretty(&cfg)
            && std::fs::write(&backup_path, json).is_ok() {
                self.state.status_center.push_notification(
                    "Settings Exported".to_string(),
                    format!("Saved backup to {}", backup_path.display()),
                    crate::ui::components::status_center::ToastSeverity::Success,
                    None,
                );
            }
        cx.notify();
    }

    pub fn import_settings_backup(&mut self, cx: &mut Context<Self>) {
        let backup_path = dirs::download_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| std::path::PathBuf::from("."))
            .join("files-rs-settings-backup.json");
        if let Ok(content) = std::fs::read_to_string(&backup_path)
            && let Ok(imported) = serde_json::from_str::<crate::config::config::AppConfig>(&content)
            {
                let settings = self.state.settings.clone();
                settings.update(cx, move |s, _cx| {
                    s.config = imported;
                    let _ = s.config.save();
                });
                self.state.status_center.push_notification(
                    "Settings Imported".to_string(),
                    format!("Restored configuration from {}", backup_path.display()),
                    crate::ui::components::status_center::ToastSeverity::Success,
                    None,
                );
            }
        cx.notify();
    }

    pub fn open_settings_json_file(&mut self, cx: &mut Context<Self>) {
        let config_path = crate::config::config::AppConfig::config_path();
        if let Some(parent) = config_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if !config_path.exists() {
            let _ = self.state.settings.read(cx).config.save();
        }
        self.open_in_ide(Some(FilesPath::from(config_path)), cx);
    }

    pub fn remove_recent_file(&mut self, path: String, cx: &mut Context<Self>) {
        let settings = self.state.settings.clone();
        settings.update(cx, move |s, _cx| {
            s.config.session.recent_paths.retain(|p| p != &path);
            let _ = s.config.save();
        });
        cx.notify();
    }

    pub fn clear_recent_files(&mut self, cx: &mut Context<Self>) {
        let settings = self.state.settings.clone();
        settings.update(cx, |s, _cx| {
            s.config.session.recent_paths.clear();
            let _ = s.config.save();
        });
        cx.notify();
    }

    /// Persist sorting and grouping changes for the active pane's current folder
    /// (or globally when `sync_folder_preferences` is enabled).
    pub(crate) fn persist_active_folder_preferences(
        &mut self,
        pane_focus: crate::core::navigation_manager::PaneFocus,
        cx: &mut Context<Self>,
    ) {
        let (
            path,
            is_directory,
            view_mode,
            zoom_level,
            sort_by,
            sort_ascending,
            folder_on_top,
            files_first,
            group_by,
            group_ascending,
            view_lock,
        ) = {
            let view = self.state.pane_view(pane_focus);
            (
                view.primary_path.clone(),
                matches!(view.target, crate::ui::views::types::ViewTarget::Directory(_)),
                view.view_mode,
                view.zoom_level,
                view.sort.column.clone(),
                view.sort.ascending,
                view.sort.folders_first,
                view.sort.files_first,
                view.group_by,
                view.group_ascending,
                view.view_lock_enabled,
            )
        };
        let settings = self.state.settings.clone();
        settings.update(cx, move |s, _cx| {
            s.config.update_folder_sort_and_group(
                &path,
                is_directory,
                view_mode,
                zoom_level,
                sort_by,
                sort_ascending,
                folder_on_top,
                files_first,
                group_by,
                group_ascending,
                view_lock,
            );
            let _ = s.config.save();
        });
    }

    pub fn set_secondary_sort(&mut self, col: crate::config::config::SortBy, cx: &mut Context<Self>) {
        let pane_focus = self.state.active_pane_focus();
        let view = self.state.pane_view_mut(pane_focus);
        view.sort.set_secondary_sort(col);
        view.bump_items_revision();
        self.sync_pane_selection_model(pane_focus, cx);
        cx.notify();
    }

    pub fn copy_image_text_ocr(&mut self, path: FilesPath, cx: &mut Context<Self>) {
        let p = path.as_path().to_path_buf();
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            crate::platform::windows::ocr_service::recognize_image_text(&p)
        });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| match res {
                    Ok(text) if !text.is_empty() => {
                        let count = text.chars().count();
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                        this.push_toast(
                            format!("Copied {count} characters via OCR"),
                            crate::ui::components::status_center::ToastSeverity::Success,
                            cx,
                        );
                    }
                    Ok(_) => {
                        this.push_toast(
                            "No text detected in image".to_string(),
                            crate::ui::components::status_center::ToastSeverity::Info,
                            cx,
                        );
                    }
                    Err(e) => {
                        this.push_toast(
                            format!("OCR failed: {e}"),
                            crate::ui::components::status_center::ToastSeverity::Warning,
                            cx,
                        );
                    }
                });
            })
            .detach();
    }

    pub fn set_sort_column(&mut self, col: crate::config::config::SortBy, cx: &mut Context<Self>) {
        let pane_focus = self.state.active_pane_focus();
        let active_path = {
            let view = self.state.pane_view_mut(pane_focus);
            view.toggle_sort(col);
            view.bump_items_revision();
            view.primary_path.clone()
        };
        let other_pane = if pane_focus == crate::core::navigation_manager::PaneFocus::Primary {
            crate::core::navigation_manager::PaneFocus::Secondary
        } else {
            crate::core::navigation_manager::PaneFocus::Primary
        };
        if self.state.pane_view(other_pane).primary_path == active_path {
            let src_sort = self.state.pane_view(pane_focus).sort.clone();
            let other = self.state.pane_view_mut(other_pane);
            other.sort = src_sort;
            other.bump_items_revision();
        }
        self.sync_pane_selection_model(pane_focus, cx);
        self.persist_active_folder_preferences(pane_focus, cx);
        cx.notify();
    }

    pub fn cycle_sort_column(&mut self, cx: &mut Context<Self>) {
        use crate::config::config::SortBy;
        let pane_focus = self.state.active_pane_focus();
        let next = match self.state.pane_view(pane_focus).sort.column {
            SortBy::Name => SortBy::DateModified,
            SortBy::DateModified => SortBy::Size,
            SortBy::Size => SortBy::Type,
            SortBy::Type => SortBy::DateCreated,
            SortBy::DateCreated => SortBy::Tag,
            SortBy::Tag => SortBy::Name,
        };
        let active_path = {
            let view = self.state.pane_view_mut(pane_focus);
            view.sort.column = next;
            view.bump_items_revision();
            view.primary_path.clone()
        };
        let other_pane = if pane_focus == crate::core::navigation_manager::PaneFocus::Primary {
            crate::core::navigation_manager::PaneFocus::Secondary
        } else {
            crate::core::navigation_manager::PaneFocus::Primary
        };
        if self.state.pane_view(other_pane).primary_path == active_path {
            let src_sort = self.state.pane_view(pane_focus).sort.clone();
            let other = self.state.pane_view_mut(other_pane);
            other.sort = src_sort;
            other.bump_items_revision();
        }
        self.sync_pane_selection_model(pane_focus, cx);
        self.persist_active_folder_preferences(pane_focus, cx);
        cx.notify();
    }

    pub fn set_sort_ascending(&mut self, ascending: bool, cx: &mut Context<Self>) {
        let pane_focus = self.state.active_pane_focus();
        let active_path = {
            let view = self.state.pane_view_mut(pane_focus);
            view.sort.ascending = ascending;
            view.bump_items_revision();
            view.primary_path.clone()
        };
        let other_pane = if pane_focus == crate::core::navigation_manager::PaneFocus::Primary {
            crate::core::navigation_manager::PaneFocus::Secondary
        } else {
            crate::core::navigation_manager::PaneFocus::Primary
        };
        if self.state.pane_view(other_pane).primary_path == active_path {
            let other = self.state.pane_view_mut(other_pane);
            other.sort.ascending = ascending;
            other.bump_items_revision();
        }
        self.sync_pane_selection_model(pane_focus, cx);
        self.persist_active_folder_preferences(pane_focus, cx);
        cx.notify();
    }

    pub fn set_group_by(&mut self, group: crate::config::config::GroupColumn, cx: &mut Context<Self>) {
        if group == crate::config::config::GroupColumn::Tag {
            self.sync_directory_tags(cx);
        }
        let pane_focus = self.state.active_pane_focus();
        let (active_path, group_ascending) = {
            let view = self.state.pane_view_mut(pane_focus);
            if view.group_by == group && group != crate::config::config::GroupColumn::None {
                view.group_ascending = !view.group_ascending;
            } else {
                view.group_by = group;
                view.group_ascending = true;
                view.collapsed_groups.clear();
                view.bouncy_scroll.set_immediate_offset(0.0);
                view.uniform_list_scroll_handle
                    .0
                    .borrow()
                    .base_handle
                    .set_offset(gpui::point(px(0.0), px(0.0)));
            }
            view.bump_items_revision();
            (view.primary_path.clone(), view.group_ascending)
        };
        let other_pane = if pane_focus == crate::core::navigation_manager::PaneFocus::Primary {
            crate::core::navigation_manager::PaneFocus::Secondary
        } else {
            crate::core::navigation_manager::PaneFocus::Primary
        };
        if self.state.pane_view(other_pane).primary_path == active_path {
            let other = self.state.pane_view_mut(other_pane);
            other.group_by = group;
            other.group_ascending = group_ascending;
            other.bump_items_revision();
        }
        self.sync_pane_selection_model(pane_focus, cx);
        self.persist_active_folder_preferences(pane_focus, cx);
        cx.notify();
    }

    pub fn toggle_toolbar_flyout(&mut self, flyout_id: &str, cx: &mut Context<Self>) {
        self.commit_rename_if_active(cx);
        if self.state.main_view.toolbar_customization.active_flyout.as_deref() == Some(flyout_id) {
            self.state.main_view.toolbar_customization.active_flyout = None;
        } else {
            self.state.main_view.toolbar_customization.active_flyout = Some(flyout_id.to_string());
            self.state.overlay_entrance_progress = 0.0;
        }
        cx.notify();
    }

    pub fn close_toolbar_flyout(&mut self, cx: &mut Context<Self>) {
        if self.state.main_view.toolbar_customization.active_flyout.is_some() {
            self.state.main_view.toolbar_customization.active_flyout = None;
            cx.notify();
        }
    }

    pub fn compress_selected_items(&mut self, cx: &mut Context<Self>) {
        let sources: Vec<std::path::PathBuf> = self
            .state
            .active_view()
            .selected_indices
            .iter()
            .filter_map(|&i| self.state.active_view().items.get(i))
            .map(|item| item.path.as_path().to_path_buf())
            .collect();
        let current_dir = self.state.active_view().primary_path.as_path().to_path_buf();
        let first_name = sources
            .first()
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "Archive".to_string());
        let destination = current_dir.join(format!("{}.zip", first_name));
        self.state.active_dialog = Some(crate::ui::components::dialogs::DialogType::CreateArchive {
            state: Box::new(
                crate::ui::dialog_services::archive_dialog::CreateArchiveState::new(
                    sources,
                    destination,
                ),
            ),
        });
        cx.notify();
    }

    pub fn extract_selected_archive(&mut self, cx: &mut Context<Self>) {
        // Check if user selected an archive item first
        if let Some(&idx) = self.state.active_view().selected_indices.iter().next()
            && let Some(item) = self.state.active_view().items.get(idx)
                && item.path.as_path().is_file()
                    && crate::storage::archive_service::ArchiveService::is_supported_archive(
                        item.path.as_path(),
                    )
                {
                    let archive_path = item.path.as_path().to_path_buf();
                    let current_dir = self.state.active_view().primary_path.as_path().to_path_buf();
                    self.open_decompress_dialog_for_path(archive_path, current_dir, cx);
                    return;
                }

        // Also support clicking Extract while browsing inside an archive
        let cur_path = self.state.active_view().primary_path.as_path().to_path_buf();
        if let Some((arch_path, _inner)) =
            crate::storage::archive_service::ArchiveService::split_archive_path(&cur_path)
        {
            let dest_dir = arch_path
                .parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|| std::path::PathBuf::from("."));
            self.open_decompress_dialog_for_path(arch_path, dest_dir, cx);
        }
    }

    /// Open the Fluent Extract Archive dialog and asynchronously scan entries & safety info.
    pub fn open_decompress_dialog_for_path(
        &mut self,
        archive_path: std::path::PathBuf,
        destination_dir: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        use crate::ui::components::dialogs::DialogType;
        use crate::ui::dialog_services::decompress_dialog::{ArchiveEntry, DecompressState};

        let mut init_state = DecompressState::new(archive_path.clone(), destination_dir);
        init_state.loading = true;
        init_state.compressed_size = std::fs::metadata(&archive_path).map(|m| m.len()).unwrap_or(0);

        self.state.active_dialog = Some(DialogType::DecompressArchive {
            state: Box::new(init_state),
        });
        cx.notify();

        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let scan_path = archive_path.clone();
        let bg = cx.background_executor().spawn(async move {
            crate::storage::archive_service::ArchiveService::list_entries_detailed(
                &scan_path,
                None,
            )
        });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    if let Some(DialogType::DecompressArchive { ref mut state }) =
                        this.state.active_dialog
                    {
                        if state.archive_path != archive_path {
                            return;
                        }
                        state.loading = false;
                        match res {
                            Ok(inv) => {
                                state.format_badge = inv.format.short_badge().to_string();
                                state.compressed_size = inv.compressed_size;
                                state.is_encrypted = inv.is_encrypted;

                                let mut top_names = std::collections::HashSet::new();
                                let entries: Vec<ArchiveEntry> = inv
                                    .entries
                                    .iter()
                                    .enumerate()
                                    .map(|(idx, e)| {
                                        if let Some(top) = e.relative_path.split('/').next()
                                            && !top.is_empty() {
                                                top_names.insert(top.to_string());
                                            }
                                        ArchiveEntry {
                                            index: idx,
                                            path: e.relative_path.clone(),
                                            is_dir: e.is_dir,
                                            size: e.size,
                                        }
                                    })
                                    .collect();
                                state.set_contents(entries);
                                // Extract into a subfolder cleanly when archive contains > 1 top-level entry
                                state.create_subfolder = top_names.len() > 1;
                                state.error = None;
                            }
                            Err(e) => {
                                state.error = Some(e.to_string());
                            }
                        }
                        cx.notify();
                    }
                });
            })
            .detach();
    }

    /// Open native Windows / OS folder picker to update the Extract dialog destination.
    pub fn browse_decompress_destination(&mut self, cx: &mut Context<Self>) {
        use crate::ui::components::dialogs::DialogType;
        let current = match &self.state.active_dialog {
            Some(DialogType::DecompressArchive { state }) => Some(state.destination.clone()),
            _ => return,
        };
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            crate::ui::dialog_services::decompress_dialog::pick_folder_native(current.as_deref())
        });
        cx.foreground_executor()
            .spawn(async move {
                if let Some(folder) = bg.await {
                    let _ = weak.update(&mut async_cx, |this, cx| {
                        if let Some(DialogType::DecompressArchive { ref mut state }) =
                            this.state.active_dialog
                        {
                            state.set_destination_path(folder);
                            state.error = None;
                            cx.notify();
                        }
                    });
                }
            })
            .detach();
    }

    /// Validate and execute archive extraction in background with ProgressEngine + zip-bomb protection.
    pub fn execute_decompress_dialog(&mut self, cx: &mut Context<Self>) {
        use crate::core::progress::OpKind;
        use crate::storage::archive_service::{
            ArchiveSafetyPolicy, ArchiveService, ExtractOptions, ExtractProgress,
        };
        use crate::ui::components::dialogs::DialogType;
        use futures::StreamExt;

        let (archive_path, destination, selected_set, create_subfolder, overwrite, open_dest, password) = {
            let Some(DialogType::DecompressArchive { ref mut state }) = self.state.active_dialog
            else {
                return;
            };
            state.sync_destination_from_text();
            if let Err(err_msg) = state.validate() {
                state.error = Some(err_msg);
                cx.notify();
                return;
            }
            let selected_set = if state.selected_entries.len() == state.contents.len()
                && !state.contents.is_empty()
            {
                None
            } else {
                let set: std::collections::HashSet<String> = state
                    .selected_entries
                    .iter()
                    .filter_map(|&idx| state.contents.get(idx))
                    .map(|e| e.path.clone())
                    .collect();
                Some(set)
            };
            (
                state.archive_path.clone(),
                state.destination.clone(),
                selected_set,
                state.create_subfolder,
                state.overwrite,
                state.open_destination,
                state.password.clone(),
            )
        };

        self.close_dialog(cx);

        let archive_name = archive_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("archive")
            .to_string();
        let progress_engine = self.state.progress_engine.clone();
        let bg_exec = cx.background_executor().clone();
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();

        cx.foreground_executor()
            .spawn(async move {
                let job_id = progress_engine
                    .start_job_with_meta(
                        format!("Extracting {}", archive_name),
                        OpKind::Extract,
                        Some(crate::core::path_util::FilesPath::new(destination.clone())),
                        0,
                    )
                    .await;
                let cancel_flag = progress_engine.cancel_flag(job_id);
                let opts = ExtractOptions {
                    archive_path: archive_path.clone(),
                    destination: destination.clone(),
                    selected_entries: selected_set,
                    create_subfolder,
                    overwrite,
                    password,
                    policy: ArchiveSafetyPolicy::default(),
                };

                let (prog_tx, mut prog_rx) = futures::channel::mpsc::unbounded::<ExtractProgress>();
                let bg = bg_exec.spawn(async move {
                    ArchiveService::extract_archive_with_options(
                        &opts,
                        |prog| {
                            let _ = prog_tx.unbounded_send(prog);
                        },
                        &cancel_flag,
                    )
                });

                while let Some(prog) = prog_rx.next().await {
                    progress_engine
                        .report_with_items(
                            job_id,
                            prog.bytes_done,
                            prog.bytes_total,
                            prog.entries_done as u64,
                            prog.entries_total as u64,
                            &prog.current_item,
                        )
                        .await;
                }

                match bg.await {
                    Ok(report) => {
                        progress_engine.complete_job(job_id).await;
                        let final_dest = report.final_destination.clone();
                        let count = report.extracted_files;
                        let _ = weak.update(&mut async_cx, |this, cx| {
                            this.state.status_center.push_notification(
                                format!("Extracted {}", archive_name),
                                format!(
                                    "{} files extracted to {}",
                                    count,
                                    final_dest.display()
                                ),
                                crate::ui::components::status_center::ToastSeverity::Success,
                                None,
                            );
                            if open_dest {
                                let pane = this.state.active_pane_focus();
                                this.navigate_pane(
                                    crate::core::path_util::FilesPath::new(final_dest),
                                    pane,
                                    cx,
                                );
                            } else {
                                this.refresh(cx);
                            }
                            cx.notify();
                        });
                    }
                    Err(e) => {
                        let msg = e.to_string();
                        progress_engine.fail_job(job_id, msg.clone()).await;
                        let _ = weak.update(&mut async_cx, |this, cx| {
                            this.state.status_center.push_notification(
                                format!("Extraction failed: {}", archive_name),
                                msg,
                                crate::ui::components::status_center::ToastSeverity::Error,
                                None,
                            );
                            cx.notify();
                        });
                    }
                }
            })
            .detach();
    }

    /// Load preview content & details cache for the currently selected item in the active pane.
    pub fn load_preview_for_selected_item(&mut self, cx: &mut Context<Self>) {
        let pane_focus = self.state.active_pane_focus();
        let selected_path = {
            let v = self.state.pane_view(pane_focus);
            v.selected_indices
                .iter()
                .next()
                .and_then(|&idx| v.items.get(idx))
                .map(|it| it.path.clone())
        };
        if let Some(p) = selected_path {
            self.load_preview_content(p.clone(), cx);
            self.update_details_cache_from_path(&p, cx);
        }
    }

    /// Toggle the Spacebar Peek Preview Modal (`QuickLook` / Finder Spacebar parity).
    pub fn toggle_peek_modal(&mut self, cx: &mut Context<Self>) {
        if self.state.main_view.show_peek_modal {
            self.close_peek_modal(cx);
            return;
        }
        let pane_focus = self.state.active_pane_focus();
        let has_items = !self.state.pane_view(pane_focus).items.is_empty();
        if !has_items {
            return;
        }
        // If no item is currently selected, select the focused or first visible item
        if self.state.pane_view(pane_focus).selected_indices.is_empty() {
            let visible = self.state.pane_view(pane_focus).visible_items_rc();
            let target_idx = self
                .state
                .pane_view(pane_focus)
                .last_clicked_index
                .or_else(|| visible.first().copied())
                .unwrap_or(0);
            self.select_item_in_pane(pane_focus, target_idx, false, false, cx);
        }
        self.state.main_view.show_peek_modal = true;
        self.load_preview_for_selected_item(cx);
        cx.notify();
    }

    pub fn close_peek_modal(&mut self, cx: &mut Context<Self>) {
        if self.state.main_view.show_peek_modal {
            self.state.main_view.show_peek_modal = false;
            self.state.main_view.peek_fullscreen = false;
            self.state.main_view.video_playing = false;
            cx.notify();
        }
    }

    pub fn open_peek_external_window(&mut self, cx: &mut Context<Self>) {
        self.state.main_view.show_peek_modal = false;
        self.state.main_view.peek_fullscreen = false;
        let parent_view = cx.entity();
        cx.defer(move |cx| {
            let bounds = Bounds::centered(None, size(px(1060.0), px(740.0)), cx);
            let opts = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(640.0), px(480.0))),
                titlebar: None,
                window_background: WindowBackgroundAppearance::Opaque,
                ..Default::default()
            };
            cx.open_window(opts, move |_win, cx| {
                cx.new(|cx| crate::ui::components::dialogs_panels::PeekWindow::new(parent_view, cx))
            })
            .detach();
        });
        cx.notify();
    }

    pub fn peek_navigate_prev(&mut self, cx: &mut Context<Self>) {
        let pane_focus = self.state.active_pane_focus();
        let visual = self.state.pane_view(pane_focus).visual_order_items();
        if visual.is_empty() {
            return;
        }
        let cur_idx = self
            .state
            .pane_view(pane_focus)
            .selected_indices
            .iter()
            .next()
            .copied()
            .unwrap_or(visual[0]);
        let pos = visual.iter().position(|&i| i == cur_idx).unwrap_or(0);
        let prev_pos = if pos > 0 { pos - 1 } else { visual.len() - 1 };
        let next_idx = visual[prev_pos];
        self.select_item_in_pane(pane_focus, next_idx, false, false, cx);
        self.scroll_item_into_view(pane_focus, next_idx);
    }

    pub fn peek_navigate_next(&mut self, cx: &mut Context<Self>) {
        let pane_focus = self.state.active_pane_focus();
        let visual = self.state.pane_view(pane_focus).visual_order_items();
        if visual.is_empty() {
            return;
        }
        let cur_idx = self
            .state
            .pane_view(pane_focus)
            .selected_indices
            .iter()
            .next()
            .copied()
            .unwrap_or(visual[0]);
        let pos = visual.iter().position(|&i| i == cur_idx).unwrap_or(0);
        let next_pos = (pos + 1) % visual.len();
        let next_idx = visual[next_pos];
        self.select_item_in_pane(pane_focus, next_idx, false, false, cx);
        self.scroll_item_into_view(pane_focus, next_idx);
    }

    pub fn toggle_video_playback(&mut self, cx: &mut Context<Self>) {
        if let Some(player) = &self.state.video_player {
            if player.is_playing() || self.state.main_view.video_playing {
                player.pause();
                self.state.main_view.video_playing = false;
            } else {
                player.play();
                self.state.main_view.video_playing = true;
            }
        } else {
            self.state.main_view.video_playing = !self.state.main_view.video_playing;
        }
        cx.notify();
        if self.state.video_player.is_none() && self.state.main_view.video_playing {
            self.start_video_playback_loop(cx);
        }
    }

    fn start_video_playback_loop(&mut self, cx: &mut Context<Self>) {
        let req_id = self.state.main_view.preview_request_id;
        let selected_path = self
            .state
            .main_view
            .selected_indices
            .iter()
            .next()
            .and_then(|&idx| self.state.main_view.items.get(idx))
            .map(|it| it.path.clone());
        let Some(video_path) = selected_path else {
            self.state.main_view.video_playing = false;
            return;
        };

        let mut async_cx = cx.to_async();
        let this_weak = cx.weak_entity();
        let bg_exec = cx.background_executor().clone();

        cx.foreground_executor()
            .spawn(async move {
                loop {
                    bg_exec.timer(std::time::Duration::from_millis(320)).await;
                    let mut should_continue = false;
                    let mut next_prog = 0.0f32;
                    let mut duration_secs = 120.0f64;
                    let mut base_poster = None;

                    let _ = this_weak.update(&mut async_cx, |this, cx| {
                        if !this.state.main_view.video_playing
                            || this.state.main_view.preview_request_id != req_id
                        {
                            this.state.main_view.video_playing = false;
                            return;
                        }
                        if let crate::ui::views::main_view::PreviewContent::Video(ref info) =
                            this.state.main_view.preview_content
                        {
                            duration_secs = info.duration_secs.unwrap_or(120.0).max(5.0);
                            base_poster = info.poster_path.clone();
                        } else {
                            this.state.main_view.video_playing = false;
                            return;
                        }
                        let step = (1.5 / duration_secs as f32).clamp(0.015, 0.08);
                        next_prog = this.state.main_view.video_progress + step;
                        if next_prog >= 1.0 {
                            next_prog = 0.0;
                        }
                        this.state.main_view.video_progress = next_prog;
                        should_continue = true;
                        cx.notify();
                    });

                    if !should_continue {
                        break;
                    }

                    let v_path = video_path.clone();
                    let target_ts = duration_secs * (next_prog as f64);
                    let frame_task = bg_exec.spawn(async move {
                        crate::storage::preview_service::extract_video_frame_at_timestamp(
                            &v_path,
                            target_ts,
                            duration_secs,
                            base_poster.as_deref(),
                        )
                    });
                    if let Some(new_frame) = frame_task.await {
                        let _ = this_weak.update(&mut async_cx, |this, cx| {
                            if this.state.main_view.preview_request_id == req_id
                                && let crate::ui::views::main_view::PreviewContent::Video(
                                    ref mut info,
                                ) = this.state.main_view.preview_content
                                {
                                    info.poster_path = Some(new_frame);
                                    cx.notify();
                                }
                        });
                    }
                }
            })
            .detach();
    }

    pub fn set_video_progress(&mut self, progress: f32, cx: &mut Context<Self>) {
        let clamped = progress.clamp(0.0, 1.0);
        self.state.main_view.video_progress = clamped;
        if let Some(player) = &self.state.video_player {
            player.seek(clamped);
        }
        cx.notify();

        let req_id = self.state.main_view.preview_request_id;
        let selected_path = self
            .state
            .main_view
            .selected_indices
            .iter()
            .next()
            .and_then(|&idx| self.state.main_view.items.get(idx))
            .map(|it| it.path.clone());
        let (duration_secs, base_poster) =
            if let crate::ui::views::main_view::PreviewContent::Video(ref info) =
                self.state.main_view.preview_content
            {
                (
                    info.duration_secs.unwrap_or(120.0).max(1.0),
                    info.poster_path.clone(),
                )
            } else {
                return;
            };
        let Some(video_path) = selected_path else {
            return;
        };

        let target_ts = duration_secs * (clamped as f64);
        let mut async_cx = cx.to_async();
        let this_weak = cx.weak_entity();
        let bg = cx.background_executor().spawn(async move {
            crate::storage::preview_service::extract_video_frame_at_timestamp(
                &video_path,
                target_ts,
                duration_secs,
                base_poster.as_deref(),
            )
        });
        cx.foreground_executor()
            .spawn(async move {
                if let Some(frame_path) = bg.await {
                    this_weak
                        .update(&mut async_cx, |this, cx| {
                            if this.state.main_view.preview_request_id == req_id
                                && let crate::ui::views::main_view::PreviewContent::Video(
                                    ref mut info,
                                ) = this.state.main_view.preview_content
                                {
                                    info.poster_path = Some(frame_path);
                                    cx.notify();
                                }
                        })
                        .ok();
                }
            })
            .detach();
    }

    pub fn step_video_time(&mut self, delta_secs: f64, cx: &mut Context<Self>) {
        let total = if let crate::ui::views::main_view::PreviewContent::Video(ref info) =
            self.state.main_view.preview_content
        {
            info.duration_secs.unwrap_or(120.0).max(5.0)
        } else {
            120.0
        };
        let delta_prog = (delta_secs / total) as f32;
        let next = (self.state.main_view.video_progress + delta_prog).clamp(0.0, 1.0);
        self.set_video_progress(next, cx);
    }

    pub fn toggle_video_mute(&mut self, cx: &mut Context<Self>) {
        self.state.main_view.video_muted = !self.state.main_view.video_muted;
        if let Some(player) = &self.state.video_player {
            player.set_muted(self.state.main_view.video_muted);
        }
        cx.notify();
    }

    /// Navigate to a specific 1-based page in the visual PDF previewer.
    pub fn pdf_select_page(&mut self, page_num: u32, cx: &mut Context<Self>) {
        let req_id = self.state.main_view.preview_request_id;
        let selected_path = self
            .state
            .main_view
            .selected_indices
            .iter()
            .next()
            .and_then(|&idx| self.state.main_view.items.get(idx))
            .map(|it| it.path.clone());
        let Some(path) = selected_path else {
            return;
        };
        let mut async_cx = cx.to_async();
        let this_weak = cx.weak_entity();
        let bg = cx.background_executor().spawn(async move {
            crate::storage::preview_service::extract_pdf_page_preview(&path, page_num)
        });
        cx.foreground_executor()
            .spawn(async move {
                if let Ok(info) = bg.await {
                    this_weak
                        .update(&mut async_cx, |this, cx| {
                            if this.state.main_view.preview_request_id == req_id {
                                this.state.main_view.preview_content =
                                    crate::ui::views::main_view::PreviewContent::Pdf(info);
                                cx.notify();
                            }
                        })
                        .ok();
                }
            })
            .detach();
    }

    pub fn pdf_prev_page(&mut self, cx: &mut Context<Self>) {
        if let crate::ui::views::main_view::PreviewContent::Pdf(ref info) =
            self.state.main_view.preview_content
            && info.current_page > 1 {
                let target = info.current_page - 1;
                self.pdf_select_page(target, cx);
            }
    }

    pub fn pdf_next_page(&mut self, cx: &mut Context<Self>) {
        if let crate::ui::views::main_view::PreviewContent::Pdf(ref info) =
            self.state.main_view.preview_content
            && info.current_page < info.page_count {
                let target = info.current_page + 1;
                self.pdf_select_page(target, cx);
            }
    }

    /// Switch the active sheet tab (`.xlsx`/`.ods`), slide (`.pptx`/`.odp`), or page (`.docx`/`.odt`/`.epub`).
    pub fn office_select_index(&mut self, target_idx: usize, cx: &mut Context<Self>) {
        let req_id = self.state.main_view.preview_request_id;
        let selected_path = self
            .state
            .main_view
            .selected_indices
            .iter()
            .next()
            .and_then(|&idx| self.state.main_view.items.get(idx))
            .map(|it| it.path.clone());
        let Some(path) = selected_path else {
            return;
        };
        let (_, ext) = crate::storage::preview_service::detect_mime_and_extension(&path);
        let mut async_cx = cx.to_async();
        let this_weak = cx.weak_entity();
        let bg = cx.background_executor().spawn(async move {
            crate::storage::preview_service::extract_office_visual_preview(&path, &ext, target_idx)
        });
        cx.foreground_executor()
            .spawn(async move {
                if let Ok(info) = bg.await {
                    this_weak
                        .update(&mut async_cx, |this, cx| {
                            if this.state.main_view.preview_request_id == req_id {
                                this.state.main_view.preview_content =
                                    crate::ui::views::main_view::PreviewContent::OfficeVisual(info);
                                cx.notify();
                            }
                        })
                        .ok();
                }
            })
            .detach();
    }

    /// Refresh mounted drives and cloud drives off the UI thread, updating Home view
    /// capacity bars and Sidebar drive metadata only when something meaningfully changed.
    pub fn refresh_drives_async(&mut self, cx: &mut Context<Self>) {
        #[cfg(windows)]
        {
            let mut async_cx = cx.to_async();
            let weak = cx.weak_entity();
            let bg = cx.background_executor().spawn(async move {
                let drives = crate::platform::windows::drive_service::enumerate_drives();
                let cloud = crate::platform::windows::cloud_drive_service::enumerate_cloud_drives();
                (drives, cloud)
            });
            cx.foreground_executor()
                .spawn(async move {
                    let (drives, cloud) = bg.await;
                    let _ = weak.update(&mut async_cx, |this, cx| {
                        let prev = &this.state.main_view.cached_drives;
                        let changed = prev.len() != drives.len()
                            || prev.iter().zip(drives.iter()).any(|(a, b)| {
                                a.root != b.root
                                    || a.total_bytes != b.total_bytes
                                    || a.free_bytes.abs_diff(b.free_bytes) >= 1_048_576
                                    || a.label != b.label
                            });
                        this.state.main_view.cached_drives = drives.clone();
                        this.state.secondary_view.cached_drives = drives.clone();
                        this.state.sidebar.refresh_drives_and_cloud(&drives, &cloud);
                        if changed {
                            cx.notify();
                        }
                    });
                })
                .detach();
        }
        #[cfg(not(windows))]
        let _ = cx;
    }

    pub fn hydrate_sidebar_and_drives_async(
        &mut self,
        is_primary_launch_window: bool,
        cx: &mut Context<Self>,
    ) {
        #[cfg(windows)]
        {
            let mut async_cx = cx.to_async();
            let weak = cx.weak_entity();
            let bg = cx.background_executor().spawn(async move {
                let drives = crate::platform::windows::drive_service::enumerate_drives();
                let cloud =
                    crate::platform::windows::cloud_drive_service::enumerate_cloud_drives();
                let (wsl_distros, wsl_running) =
                    crate::platform::windows::wsl_service::enumerate_wsl_distros_with_running();
                let qa_pins = crate::platform::windows::quick_access_service::enumerate_quick_access_pinned_dirs();
                crate::platform::windows::quick_access_service::update_quick_access_cache(
                    qa_pins.clone(),
                );
                (drives, cloud, wsl_distros, wsl_running, qa_pins)
            });
            cx.foreground_executor()
                .spawn(async move {
                    let (drives, cloud, wsl_distros, wsl_running, qa_pins) = bg.await;
                    let should_index_drives = weak
                        .update(&mut async_cx, |this, cx| {
                            this.state.main_view.cached_drives = drives.clone();
                            this.state.secondary_view.cached_drives = drives.clone();
                            let cfg = this.state.settings.read(cx).config.clone();
                            this.state.sidebar.apply_async_hydration(
                                &cfg,
                                &drives,
                                &cloud,
                                &wsl_distros,
                                wsl_running,
                                &qa_pins,
                            );
                            this.load_sidebar_shell_icons(cx);
                            cx.notify();
                            is_primary_launch_window && cfg.view.index_all_drives_folder_sizes
                        })
                        .unwrap_or(false);

                    if should_index_drives {
                        async_cx
                            .background_executor()
                            .timer(std::time::Duration::from_secs(5))
                            .await;
                        let _ = weak.update(&mut async_cx, |this, cx| {
                            this.trigger_index_all_drives(false, cx);
                        });
                    }
                })
                .detach();
        }
        #[cfg(not(windows))]
        {
            let _ = (is_primary_launch_window, cx);
        }
    }

    pub fn start_wsl_distro(&mut self, name: String, navigate_after: bool, cx: &mut Context<Self>) {
        let key = name.to_ascii_lowercase();
        if !self.state.sidebar.wsl_busy.insert(key.clone()) {
            return;
        }
        if navigate_after {
            self.push_toast(
                format!("Starting WSL distro '{}'...", name),
                crate::ui::components::status_center::ToastSeverity::Info,
                cx,
            );
        } else {
            cx.notify();
        }
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let name_bg = name.clone();
        let bg = cx.background_executor().spawn(async move {
            crate::platform::windows::wsl_service::start_wsl_distro(&name_bg)
        });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    this.state.sidebar.wsl_busy.remove(&key);
                    match res {
                        Ok(()) => {
                            this.state.sidebar.wsl_running.insert(key);
                            if navigate_after {
                                let root = crate::ui::components::sidebar_state::wsl_distro_root(&name);
                                this.navigate(root, cx);
                            } else {
                                this.push_toast(
                                    format!("Started WSL distro '{}'", name),
                                    crate::ui::components::status_center::ToastSeverity::Success,
                                    cx,
                                );
                            }
                        }
                        Err(e) => {
                            this.push_toast(
                                e.to_string(),
                                crate::ui::components::status_center::ToastSeverity::Error,
                                cx,
                            );
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
    }

    pub fn stop_wsl_distro(&mut self, name: String, cx: &mut Context<Self>) {
        let key = name.to_ascii_lowercase();
        if !self.state.sidebar.wsl_busy.insert(key.clone()) {
            return;
        }
        cx.notify();
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let name_bg = name.clone();
        let bg = cx.background_executor().spawn(async move {
            crate::platform::windows::wsl_service::stop_wsl_distro(&name_bg)
        });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    this.state.sidebar.wsl_busy.remove(&key);
                    match res {
                        Ok(()) => {
                            this.state.sidebar.wsl_running.remove(&key);
                            this.push_toast(
                                format!("Stopped WSL distro '{}'", name),
                                crate::ui::components::status_center::ToastSeverity::Info,
                                cx,
                            );
                        }
                        Err(e) => {
                            this.push_toast(
                                e.to_string(),
                                crate::ui::components::status_center::ToastSeverity::Error,
                                cx,
                            );
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
    }

    /// Synchronize all sidebar visibility, collapsed, width, section order/collapse,
    /// hidden sections, and expanded folder tree paths into `SettingsModel` and persist.
    pub fn sync_sidebar_config(&mut self, cx: &mut Context<Self>) {
        let sidebar_visible = self.state.sidebar_visible;
        let sidebar_collapsed = self.state.sidebar.collapsed;
        let sidebar_width = if sidebar_collapsed {
            if self.state.sidebar.previous_width
                >= crate::ui::constants::UiConstants::SIDEBAR_WIDTH_MIN_RAW as f32
            {
                Some(self.state.sidebar.previous_width)
            } else {
                None
            }
        } else {
            Some(self.state.sidebar.width)
        };
        let section_order: Vec<String> = self
            .state
            .sidebar
            .section_display_order
            .iter()
            .map(|id| format!("{:?}", id))
            .collect();
        let hidden_sections: Vec<String> = self
            .state
            .sidebar
            .hidden_sections
            .iter()
            .map(|id| format!("{:?}", id))
            .collect();
        let mut section_collapsed = std::collections::HashMap::new();
        for section in &self.state.sidebar.sections {
            section_collapsed.insert(format!("{:?}", section.id), section.collapsed);
        }
        let expanded_paths: Vec<String> = self
            .state
            .sidebar
            .expanded_paths
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        let pinned_locations = self.state.sidebar.pinned_paths_ordered();
        let section_item_order = self.state.sidebar.section_item_orders_map();

        let settings = self.state.settings.clone();
        settings.update(cx, |s, _cx| {
            s.config.sidebar.sidebar_visible = sidebar_visible;
            s.config.sidebar.sidebar_collapsed = sidebar_collapsed;
            if let Some(w) = sidebar_width {
                s.config.sidebar.sidebar_width = Some(w);
            }
            s.config.sidebar.section_order = Some(section_order);
            s.config.sidebar.hidden_sections = Some(hidden_sections);
            s.config.sidebar.section_collapsed = Some(section_collapsed);
            s.config.sidebar.expanded_paths = expanded_paths;
            s.config.sidebar.section_item_order = section_item_order;
            if !pinned_locations.is_empty() {
                s.config.sidebar.pinned_locations = pinned_locations;
            }
            let _ = s.config.save();
        });
    }

    /// Move a pinned sidebar item up (`delta = -1`) or down (`delta = 1`) and persist.
    pub fn move_pinned_item(&mut self, path: &FilesPath, delta: isize, cx: &mut Context<Self>) {
        let Some(sec_idx) = self
            .state
            .sidebar
            .sections
            .iter()
            .position(|s| s.id == crate::ui::components::sidebar_state::SectionId::Favorites)
        else {
            return;
        };
        let Some(item_idx) = self.state.sidebar.sections[sec_idx].items.iter().position(|it| {
            matches!(
                &it.id,
                crate::ui::components::sidebar_state::SidebarItemId::Pinned(p) if p == path
            )
        }) else {
            return;
        };
        let target = item_idx as isize + delta;
        if target < 0 || target >= self.state.sidebar.sections[sec_idx].items.len() as isize {
            return;
        }
        self.state.sidebar.swap_items(
            crate::ui::components::sidebar_state::SectionId::Favorites,
            item_idx,
            target as usize,
        );
        self.sync_sidebar_config(cx);
        cx.notify();
    }

    /// Lazily load immediate subfolders for an expanded sidebar tree node.
    pub fn load_sidebar_tree_children(&mut self, path: FilesPath, cx: &mut Context<Self>) {
        if self.state.sidebar.tree_children.contains_key(&path)
            || self.state.sidebar.tree_loading.contains(&path)
        {
            return;
        }

        self.state.sidebar.tree_loading.insert(path.clone());

        let mut async_cx = cx.to_async();
        let weak = cx.weak_entity();
        let target_path = path.clone();

        let bg = cx.background_executor().spawn(async move {
            let mut children = Vec::new();
            let Ok(entries) = std::fs::read_dir(path.as_path()) else {
                return children;
            };
            for entry in entries.flatten() {
                if !entry.file_type().is_ok_and(|ft| ft.is_dir()) {
                    continue;
                }
                let label = entry.file_name().to_string_lossy().into_owned();
                if label.eq_ignore_ascii_case("$RECYCLE.BIN")
                    || label.eq_ignore_ascii_case("System Volume Information")
                {
                    continue;
                }
                let sub_path = entry.path();
                let has_subfolders = std::fs::read_dir(&sub_path).is_ok_and(|sub_entries| {
                    sub_entries
                        .flatten()
                        .any(|sub_entry| sub_entry.file_type().is_ok_and(|ft| ft.is_dir()))
                });
                children.push(crate::ui::components::sidebar_state::SidebarTreeChild {
                    path: FilesPath::from(sub_path),
                    label,
                    has_subfolders,
                });
            }
            children.sort_by(|a, b| crate::ui::views::helpers::natural_cmp(&a.label, &b.label));
            children
        });

        cx.foreground_executor()
            .spawn(async move {
                let children = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    this.state.sidebar.tree_loading.remove(&target_path);
                    this.state.sidebar.tree_children.insert(target_path, children);
                    this.load_sidebar_shell_icons(cx);
                    cx.notify();
                });
            })
            .detach();
    }

    /// Toggle expansion of a directory node in the sidebar tree and lazily load its immediate subfolders.
    pub fn toggle_sidebar_item_expand(&mut self, path: FilesPath, cx: &mut Context<Self>) {
        if self.state.sidebar.expanded_paths.remove(&path) {
            self.sync_sidebar_config(cx);
            cx.notify();
            return;
        }

        self.state.sidebar.expanded_paths.insert(path.clone());
        self.sync_sidebar_config(cx);
        self.load_sidebar_tree_children(path, cx);
        cx.notify();
    }

    /// Snapshot current tabs & dual-pane layout into a named workspace.
    pub fn save_named_workspace(&mut self, name: String, cx: &mut Context<Self>) {
        let trimmed = name.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        let nav = self.state.navigation.read(cx);
        let tabs: Vec<crate::config::config::TabSession> = nav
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
        let active_tab_index = nav.tabs.active_tab_index;
        let pane_layout = match nav.pane_layout {
            crate::core::navigation_manager::PaneLayout::Horizontal
            | crate::core::navigation_manager::PaneLayout::DualHorizontal => {
                "horizontal".to_string()
            }
            crate::core::navigation_manager::PaneLayout::Vertical
            | crate::core::navigation_manager::PaneLayout::DualVertical => "vertical".to_string(),
            crate::core::navigation_manager::PaneLayout::Single => "single".to_string(),
        };
        let active_pane = match nav.active_pane {
            crate::core::navigation_manager::PaneFocus::Secondary => "secondary".to_string(),
            crate::core::navigation_manager::PaneFocus::Primary => "primary".to_string(),
        };
        let ws = crate::config::config::NamedWorkspace {
            name: trimmed.clone(),
            tabs,
            active_tab_index,
            pane_layout,
            active_pane,
        };
        let settings_entity = self.state.settings.clone();
        settings_entity.update(cx, |s, _| {
            s.config
                .session
                .saved_workspaces
                .retain(|w| !w.name.eq_ignore_ascii_case(&trimmed));
            s.config.session.saved_workspaces.push(ws);
        });
        let _ = settings_entity.read(cx).config().save();
        self.push_toast(
            format!("Saved workspace '{}'", trimmed),
            crate::ui::components::status_center::ToastSeverity::Success,
            cx,
        );
    }

    /// Restore a previously saved named workspace by name.
    pub fn restore_named_workspace(&mut self, name: &str, cx: &mut Context<Self>) {
        let ws = self
            .state
            .settings
            .read(cx)
            .config
            .session
            .saved_workspaces
            .iter()
            .find(|w| w.name.eq_ignore_ascii_case(name))
            .cloned();
        let Some(ws) = ws else {
            return;
        };
        if ws.tabs.is_empty() {
            return;
        }
        let new_tabs: Vec<crate::core::navigation_manager::TabState> = ws
            .tabs
            .iter()
            .map(|t| {
                let path = FilesPath::new(&t.path);
                let mut ts = crate::core::navigation_manager::TabState::new_with_zoom(
                    path,
                    t.view_mode,
                    t.zoom_level,
                );
                ts.secondary_pane_path = t
                    .secondary_pane_path
                    .as_ref()
                    .map(FilesPath::new);
                ts
            })
            .collect();
        let active_index = ws.active_tab_index.min(new_tabs.len() - 1);
        let pane_layout = match ws.pane_layout.as_str() {
            "horizontal" => crate::core::navigation_manager::PaneLayout::DualHorizontal,
            "vertical" => crate::core::navigation_manager::PaneLayout::DualVertical,
            _ => crate::core::navigation_manager::PaneLayout::Single,
        };
        let active_pane = match ws.active_pane.as_str() {
            "secondary" => crate::core::navigation_manager::PaneFocus::Secondary,
            _ => crate::core::navigation_manager::PaneFocus::Primary,
        };

        self.state.navigation.update(cx, |nav, _| {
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
        self.sync_active_tab_to_views(cx);
        if self.state.main_view.pane_type == crate::ui::views::main_view::PaneType::Dual {
            self.sync_secondary_pane_on_split(cx);
        }
        self.push_toast(
            format!("Restored workspace '{}'", ws.name),
            crate::ui::components::status_center::ToastSeverity::Info,
            cx,
        );
    }

    /// Delete a saved named workspace by name.
    pub fn delete_named_workspace(&mut self, name: &str, cx: &mut Context<Self>) {
        let settings_entity = self.state.settings.clone();
        settings_entity.update(cx, |s, _| {
            s.config
                .session
                .saved_workspaces
                .retain(|w| !w.name.eq_ignore_ascii_case(name));
        });
        let _ = settings_entity.read(cx).config().save();
        cx.notify();
    }
}


/// Recursively copy a directory (SendTo folder targets, folder-with-selection
/// support). Best-effort: ignores individual failures.
fn copy_dir_recursive(src: &std::path::Path, dest: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dest)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let from = entry.path();
        let to = dest.join(entry.file_name());
        if from.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else {
            std::fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod rename_conflict_tests {
    use super::AppWindow;

    #[test]
    fn test_unique_rename_candidate_increments_cleanly() {
        let dir = std::env::temp_dir().join(format!(
            "files_rs_rename_cand_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("report.txt"), b"a").unwrap();
        std::fs::write(dir.join("report (2).txt"), b"b").unwrap();

        let cand = AppWindow::unique_rename_candidate(&dir, "report.txt");
        assert_eq!(cand, "report (3).txt");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_detect_rename_conflict_checks_collisions_and_same_case() {
        let dir = std::env::temp_dir().join(format!(
            "files_rs_rename_conf_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("Alpha.txt");
        let b = dir.join("Beta.txt");
        std::fs::write(&a, b"a").unwrap();
        std::fs::write(&b, b"b").unwrap();

        // Renaming Alpha.txt -> Beta.txt must trigger a conflict!
        assert!(AppWindow::detect_rename_conflict(&a, "Alpha.txt", &b, "Beta.txt"));

        // Renaming Alpha.txt -> Gamma.txt (doesn't exist) has no conflict
        let g = dir.join("Gamma.txt");
        assert!(!AppWindow::detect_rename_conflict(&a, "Alpha.txt", &g, "Gamma.txt"));

        // Case-only rename on the same file (Alpha.txt -> alpha.txt) on Windows is allowed
        let a_lower = dir.join("alpha.txt");
        #[cfg(windows)]
        assert!(!AppWindow::detect_rename_conflict(
            &a,
            "Alpha.txt",
            &a_lower,
            "alpha.txt"
        ));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
