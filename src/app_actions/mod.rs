use crate::app_state::{AppWindow, SidebarPinnedDragState, TagState};
use crate::config::config::ViewMode;
use crate::core::path_util::FilesPath;
use crate::ui::components::clipboard_manager::{ClipboardItem, ClipboardState};
use crate::ui::components::dialogs::{DialogType, SettingsTab};
use crate::ui::views::main_view::GroupDragState;
use gpui::*;

use crate::platform::windows::recycle_bin_service::RecycleBinService;

mod archives_media_sidebar;
mod context_menu_recycle;
mod file_ops_rename;
mod preview;
mod settings_toggles;
mod tools_and_usage;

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
                        let dir_wide: Option<Vec<u16>> =
                            crate::platform::shell::resolve_launch_working_dir(simplified).map(
                                |par| {
                                    par.as_os_str()
                                        .encode_wide()
                                        .chain(std::iter::once(0))
                                        .collect()
                                },
                            );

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

    // â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€
    // Group item drag-and-drop reorder
    // â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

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

    // â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€
    // Sidebar pinned item drag-and-drop reorder
    // â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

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
        let ctx_paths: Option<Vec<FilesPath>> = match self.state.active_dialog.as_ref() {
            Some(crate::ui::components::dialogs::DialogType::ContextMenu {
                selected_paths,
                ..
            }) if matches!(
                self.state.main_view.target,
                crate::ui::views::types::ViewTarget::DiskUsage(_)
            ) && !selected_paths.is_empty() =>
            {
                Some(selected_paths.iter().map(FilesPath::new).collect())
            }
            _ => None,
        };
        let paths: Vec<FilesPath> = if let Some(p) = ctx_paths {
            p
        } else {
            let active_view = self.state.active_view();
            let indices: Vec<usize> = active_view.selected_indices.iter().copied().collect();
            indices
                .iter()
                .filter_map(|&idx| active_view.items.get(idx))
                .map(|item| item.path.clone())
                .collect()
        };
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
        let ctx_paths: Option<Vec<FilesPath>> = match self.state.active_dialog.as_ref() {
            Some(crate::ui::components::dialogs::DialogType::ContextMenu {
                selected_paths,
                ..
            }) if matches!(
                self.state.main_view.target,
                crate::ui::views::types::ViewTarget::DiskUsage(_)
            ) && !selected_paths.is_empty() =>
            {
                Some(selected_paths.iter().map(FilesPath::new).collect())
            }
            _ => None,
        };
        let paths: Vec<FilesPath> = if let Some(p) = ctx_paths {
            p
        } else {
            let active_view = self.state.active_view();
            let indices: Vec<usize> = active_view.selected_indices.iter().copied().collect();
            indices
                .iter()
                .filter_map(|&idx| active_view.items.get(idx))
                .map(|item| item.path.clone())
                .collect()
        };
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
        let ctx_paths: Option<Vec<String>> = match self.state.active_dialog.as_ref() {
            Some(crate::ui::components::dialogs::DialogType::ContextMenu {
                selected_paths,
                ..
            }) if matches!(
                self.state.main_view.target,
                crate::ui::views::types::ViewTarget::DiskUsage(_)
            ) && !selected_paths.is_empty() =>
            {
                Some(
                    selected_paths
                        .iter()
                        .map(|p| p.to_string_lossy().into_owned())
                        .collect(),
                )
            }
            _ => None,
        };
        let active_view = self.state.active_view();
        let selected_paths: Vec<String> = if let Some(p) = ctx_paths {
            p
        } else {
            let mut indices: Vec<usize> = active_view.selected_indices.iter().copied().collect();
            indices.sort_unstable();
            indices
                .into_iter()
                .filter_map(|idx| active_view.items.get(idx))
                .map(|item| item.path.as_path().to_string_lossy().to_string())
                .collect()
        };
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
                    TransferOutcome, run_copy_job_interactive_rt, run_move_job_interactive_rt,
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
                    run_move_job_interactive_rt(
                        progress_engine.clone(),
                        job_id,
                        sources,
                        target_path,
                        Some(conflict_tx),
                    )
                    .await
                } else {
                    run_copy_job_interactive_rt(
                        progress_engine.clone(),
                        job_id,
                        sources,
                        target_path,
                        Some(conflict_tx),
                    )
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
                        if total >= 2 {
                            let op_str = op_type.to_string();
                            async_cx
                                .background_executor()
                                .spawn(async move {
                                    let svc = crate::platform::windows::toast_service::ToastService::new();
                                    let _ = crate::core::transfer::io_handle()
                                        .block_on(svc.operation_complete(&op_str, total));
                                })
                                .detach();
                        }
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

    /// Resolve a `.lnk` shortcut off-thread and navigate to its target's parent directory,
    /// selecting the target item (or opening the folder if the target is a directory).
    pub fn open_shortcut_target_location(
        &mut self,
        lnk_path: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            let fp = FilesPath::from(lnk_path);
            crate::core::shortcut_service::ShortcutService::get_target(&fp)
        });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| match res {
                    Ok(target) => {
                        let target_pb = target.as_path().to_path_buf();
                        if target_pb.is_dir() {
                            this.navigate(target, cx);
                        } else if let Some(parent) = target_pb.parent() {
                            let parent_fp = FilesPath::from(parent.to_path_buf());
                            let target_name = target_pb
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string());
                            this.navigate(parent_fp, cx);
                            if let Some(name) = target_name {
                                this.push_toast(
                                    format!("Opened location of {name}"),
                                    crate::ui::components::status_center::ToastSeverity::Info,
                                    cx,
                                );
                            }
                        } else {
                            this.push_toast(
                                "Shortcut target parent directory not found".to_string(),
                                crate::ui::components::status_center::ToastSeverity::Warning,
                                cx,
                            );
                        }
                    }
                    Err(e) => {
                        this.push_toast(
                            format!("Could not resolve shortcut target: {e}"),
                            crate::ui::components::status_center::ToastSeverity::Warning,
                            cx,
                        );
                    }
                });
            })
            .detach();
    }

}
/// Recursively copy a directory (SendTo folder targets, folder-with-selection
/// support). Best-effort: ignores individual failures.
pub(super) fn copy_dir_recursive(src: &std::path::Path, dest: &std::path::Path) -> std::io::Result<()> {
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
        #[cfg_attr(not(windows), allow(unused_variables))]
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
