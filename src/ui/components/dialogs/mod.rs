use crate::ui::components::text_input::{
    render_text_input, TextInputMode, TextInputState, TextInputStyle,
};
use crate::ui::constants::UiConstants;
use gpui::*;
use std::rc::Rc;
use std::sync::Arc;

pub mod disk_usage_dialog;
mod file_dialogs;
pub mod file_tools_dialog;
pub mod hash_checker_dialog;
mod status_center;
mod utility_dialogs;

#[derive(Debug, Clone, PartialEq)]
pub enum SidebarMenuTarget {
    Item {
        label: String,
        path: Option<String>,
        is_pinned: bool,
    },
    HomeDrive {
        label: String,
        path: String,
        drive_type: crate::platform::drive_service::DriveType,
        is_pinned: bool,
    },
    HomeQuickAccess {
        label: String,
        path: String,
        is_custom_pinned: bool,
    },
    Group {
        section_id: crate::ui::components::sidebar_state::SectionId,
    },
    Background,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
/// Which flyout submenu is open inside a context menu (Files-community
/// parity: Layout / Sort by / Group by / New / Open with / Compress / Send
/// to expand as hover flyouts instead of flat sections).
pub enum SubmenuKind {
    Layout,
    SortBy,
    GroupBy,
    New,
    OpenWith,
    Compress,
    FileTools,
    SendTo,
    FileTags,
    ShowMore,
}

#[derive(Debug, Clone, PartialEq)]
pub enum DialogType {
    Rename {
        item_index: usize,
        current_name: String,
        input: TextInputState,
    },
    AddItem {
        is_folder: bool,
        input: TextInputState,
    },
    Dynamic {
        title: String,
        message: String,
    },
    /// Read-only item properties sheet (Alt+Enter).
    Properties {
        item: crate::domain::metadata::FileItem,
    },
    BulkRename {
        item_indices: Vec<usize>,
        preview_names: Vec<String>,
        find_input: TextInputState,
        replace_input: TextInputState,
        focused_field: usize,
        use_regex: bool,
    },
    /// WizTree-style 2D Squarified Treemap & Disk Usage Analyzer dialog.
    DiskUsage {
        state: Box<disk_usage_dialog::DiskUsageDialogState>,
    },
    /// Filee-style parameter popover for Resize / Target-Size / PDF / GIF / Archive tools.
    FileTools {
        state: Box<file_tools_dialog::FileToolsDialogState>,
    },
    /// `hash-checker`-style single-pass multi-digest checksum verifier.
    HashChecker {
        state: Box<hash_checker_dialog::HashCheckerDialogState>,
    },
    ContextMenu {
        item_index: Option<usize>,
        position: Point<Pixels>,
        /// Pre-read data to avoid view.read(cx) crash during render
        has_selection: bool,
        selected_path: Option<crate::core::path_util::FilesPath>,
        selected_count: usize,
        is_dir: bool,
        open_submenu: Option<SubmenuKind>,
        selected_paths: Vec<std::path::PathBuf>,
        current_dir: std::path::PathBuf,
        /// Inline classic ("Show more options") entries, loaded on first hover.
        classic: Option<Vec<crate::platform::classic_menu::ClassicMenuEntry>>,
        classic_loading: bool,
        /// Open path (indices) inside nested classic submenus.
        classic_open: Vec<usize>,
        /// True when flyouts must open to the left (no room on the right).
        flip: bool,
        /// Expanded style: classic items inlined, no ShowMore row.
        expanded: bool,
        /// Viewport-derived cap: the menu scrolls internally past this.
        max_h: f32,
        /// Pre-read window width to avoid view.read(cx) crash during render
        win_w: f32,
        /// Pre-read window height to avoid view.read(cx) crash during render
        win_h: f32,
        /// Scroll offset for the items viewport
        scroll_offset: f32,
        current_sort: crate::config::config::SortBy,
        current_group: crate::config::config::GroupColumn,
        is_pinned_to_sidebar: bool,
        available_tags: Vec<crate::config::config::TagDefinition>,
        item_tags: Vec<String>,
    },
    /// Sidebar context menu with target details
    SidebarContextMenu {
        target: SidebarMenuTarget,
        position: Point<Pixels>,
        reorder_mode: bool,
        hidden_sections: Vec<crate::ui::components::sidebar_state::SectionId>,
        /// Distance from click Y to window bottom edge, for flip-up positioning.
        /// When > 0, the menu bottom is placed `bottom_y` above the window bottom.
        bottom_y: f32,
    },
    /// Breadcrumb sibling folders dropdown
    SiblingDropdown {
        parent_path: crate::core::path_util::FilesPath,
        siblings: Vec<crate::core::path_util::FilesPath>,
    },
    /// Status & Notification Center showing live transfer jobs, conflicts, and notifications
    StatusCenter {
        active_operations: Vec<crate::core::progress::FileOperationJob>,
        expanded: Vec<uuid::Uuid>,
        notifications: Vec<crate::ui::components::status_center::NotificationItem>,
        conflicts: Vec<crate::ui::components::status_center::ConflictInfo>,
        active_filter: crate::ui::components::status_center::StatusCenterFilter,
        selected_index: usize,
        position: Option<Point<Pixels>>,
    },
    /// Tab context menu (shown on right-click of tab)
    TabContextMenu {
        tab_index: usize,
        position: Point<Pixels>,
        tab_count: usize,
        is_pinned: bool,
        can_reopen_closed: bool,
        other_windows: Vec<(u64, String)>,
    },
    /// Tab actions dropdown (shown on click of tab actions button)
    TabActionsDropdown {
        position: Point<Pixels>,
        open_tabs: Vec<(usize, String, String, bool, bool)>,
        can_reopen_closed: bool,
        is_dual_pane: bool,
    },
    /// Column visibility toggle menu (shown on right-click of column header)
    ColumnVisibilityMenu {
        position: Point<Pixels>,
    },
    /// Toolbar customization dialog
    ToolbarCustomization,
    /// Create shortcut dialog
    CreateShortcut {
        state: Box<crate::ui::dialog_services::shortcut_dialog::CreateShortcutState>,
    },
    /// Reorder sidebar items dialog
    ReorderSidebarItems,
    /// Create Archive Dialog
    CreateArchive {
        state: Box<crate::ui::dialog_services::archive_dialog::CreateArchiveState>,
    },
    /// Decompress Archive Dialog
    DecompressArchive {
        state: Box<crate::ui::dialog_services::decompress_dialog::DecompressState>,
    },
    /// Custom Properties Dialog (Compatibility, Signatures, etc.)
    CustomProperties {
        state: Box<crate::ui::dialog_services::custom_properties_dialog::CustomPropertiesState>,
    },
    /// Conflict Resolution Dialog for file operations
    Conflict {
        state: Box<crate::ui::dialog_services::conflict_dialog::ConflictDialogState>,
    },
    /// Delete confirmation modal driven by `delete_confirmation_policy`
    ConfirmDelete {
        paths: Vec<std::path::PathBuf>,
        permanent: bool,
    },
    /// Side-by-side 2-file text diff modal
    FileDiff {
        left_path: std::path::PathBuf,
        right_path: std::path::PathBuf,
        result: Option<files_core::file_diff::DiffResult>,
        error: Option<String>,
        loading: bool,
    },
    /// Connect to a remote server / cloud bucket (`s3://`, `sftp://`, `ftp://`, `webdavs://`, `\\server\share`)
    ConnectRemote {
        input: crate::ui::components::text_input::TextInputState,
    },
    /// Recursive directory comparison and non-destructive two-way folder sync dialog
    FolderSync {
        left_dir: std::path::PathBuf,
        right_dir: std::path::PathBuf,
        report: Option<files_core::folder_sync::FolderDiffReport>,
        summary: Option<files_core::folder_sync::SyncExecutionSummary>,
        error: Option<String>,
        loading: bool,
        syncing: bool,
    },
    /// PIN-authenticated LAN P2P file drop dialog (`Ferry` parity)
    LanShare {
        file_path: Option<std::path::PathBuf>,
        peer_input: crate::ui::components::text_input::TextInputState,
        pin_input: crate::ui::components::text_input::TextInputState,
        active_field: u8,
        listen_port: Option<u16>,
        listen_pin: Option<String>,
        status: Option<String>,
        busy: bool,
    },
    /// Rename Conflict Resolution Dialog (prevents silent overwrite on duplicate name)
    RenameConflict {
        pane_focus: crate::core::navigation_manager::PaneFocus,
        item_index: usize,
        old_path: std::path::PathBuf,
        old_name: String,
        new_path: std::path::PathBuf,
        new_name: String,
        suggested_name: String,
        source_size: u64,
        source_modified: String,
        source_is_dir: bool,
        existing_size: u64,
        existing_modified: String,
        existing_is_dir: bool,
    },
    /// Clone Repository Dialog
    CloneRepo {
        state: Box<crate::ui::dialog_services::clone_repo_dialog::CloneRepoState>,
    },
    /// Zoom slider / view mode switcher popover
    ZoomSlider {
        position: Point<Pixels>,
        /// Live zoom_level snapshot â€” updated alongside main_view.zoom_level during drag
        current_zoom: f32,
        /// Snapshot of view_mode at creation time
        current_mode: crate::config::config::ViewMode,
        /// Whether folder view lock is enabled
        is_locked: bool,
    },
    /// Restore Crashed Session Dialog
    RestoreCrashedSession {
        crash_count: u32,
        last_path: String,
    },
    /// Unhide sections dialog — shows hidden groups and lets user select which to restore
    UnhideSections {
        hidden_sections: Vec<crate::ui::components::sidebar_state::SectionId>,
    },
    /// Named Workspace Switcher (`Ctrl+Shift+W`)
    WorkspaceSwitcher {
        input: TextInputState,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingsTab {
    General,
    Appearance,
    Layout,
    Folders,
    Tags,
    Actions,
    Toolbar,
    Advanced,
    DevTools,
    About,
}

/// Interactive state for recording a new keyboard or mouse combination in Settings -> Actions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyBindingRecorderState {
    pub action: crate::core::action_registry::ActionKind,
    pub is_add_mode: bool,
    pub recorded_combo: Option<crate::core::action_registry::KeyCombination>,
    pub conflict_action: Option<crate::core::action_registry::ActionKind>,
    pub validation_error: Option<String>,
}

/// Interactive UI state for the Settings page (expanders, search, shortcut recorder, tag editor, IDE editor).
#[derive(Debug, Clone)]
pub struct SettingsUiState {
    pub search_query: String,
    pub search_input: TextInputState,
    pub search_focused: bool,
    pub expanded_sections: std::collections::HashSet<String>,
    pub actions_search_query: String,
    pub actions_search_input: TextInputState,
    pub actions_search_focused: bool,
    pub actions_filter: String,
    pub recorder: Option<KeyBindingRecorderState>,
    pub confirming_restore_defaults: bool,
    pub pending_delete_action: Option<crate::core::action_registry::ActionKind>,
    pub is_creating_tag: bool,
    pub new_tag_name: String,
    pub new_tag_input: TextInputState,
    pub new_tag_color: String,
    pub editing_tag_index: Option<usize>,
    pub editing_tag_name: String,
    pub editing_tag_color: String,
    pub is_editing_ide: bool,
    pub edit_ide_name: String,
    pub edit_ide_path: String,
    pub ide_focused_field: Option<String>,
    pub custom_terminal_path: TextInputState,
    pub custom_terminal_args: TextInputState,
    pub terminal_focused_field: Option<String>,
    pub disk_thumb_count: usize,
    pub disk_thumb_bytes: u64,
    pub thumb_slider_dragging: bool,
    pub thumb_slider_track_bounds: std::sync::Arc<std::sync::Mutex<(f32, f32)>>,
}

impl Default for SettingsUiState {
    fn default() -> Self {
        let mut expanded = std::collections::HashSet::new();
        for key in [
            "home_quick_access",
            "home_drives",
            "home_network",
            "home_file_tags",
            "home_recent_files",
            "general_startup",
            "general_widgets",
            "general_context_menu",
            "appearance_theme_colors",
            "appearance_address_bar",
            "appearance_toolbar",
            "layout_sort",
            "layout_group",
            "layout_columns",
            "folders_hidden",
            "folders_single_click",
            "folders_sizes",
            "actions_mouse",
            "actions_commands",
            "tags_list",
            "devtools_ide",
            "advanced_cache",
            "about_feedback",
            "about_oss",
        ] {
            expanded.insert(key.to_string());
        }
        Self {
            search_query: String::new(),
            search_input: TextInputState::default(),
            search_focused: false,
            expanded_sections: expanded,
            actions_search_query: String::new(),
            actions_search_input: TextInputState::default(),
            actions_search_focused: false,
            actions_filter: "all".to_string(),
            recorder: None,
            confirming_restore_defaults: false,
            pending_delete_action: None,
            is_creating_tag: false,
            new_tag_name: String::new(),
            new_tag_input: TextInputState::default(),
            new_tag_color: "#0078D4".to_string(),
            editing_tag_index: None,
            editing_tag_name: String::new(),
            editing_tag_color: "#0078D4".to_string(),
            is_editing_ide: false,
            edit_ide_name: "Visual Studio Code".to_string(),
            edit_ide_path: "code".to_string(),
            ide_focused_field: None,
            custom_terminal_path: TextInputState::default(),
            custom_terminal_args: TextInputState::default(),
            terminal_focused_field: None,
            disk_thumb_count: 0,
            disk_thumb_bytes: 0,
            thumb_slider_dragging: false,
            thumb_slider_track_bounds: std::sync::Arc::new(std::sync::Mutex::new((0.0, 0.0))),
        }
    }
}

impl SettingsUiState {
    pub fn sync_from_inputs(&mut self) {
        self.search_query = self.search_input.text.clone();
        self.actions_search_query = self.actions_search_input.text.clone();
        self.new_tag_name = self.new_tag_input.text.clone();
    }

    pub fn clear_search(&mut self) {
        self.search_query.clear();
        self.search_input.clear();
    }

    pub fn clear_actions_search(&mut self) {
        self.actions_search_query.clear();
        self.actions_search_input.clear();
    }

    pub fn is_expanded(&self, key: &str) -> bool {
        self.expanded_sections.contains(key)
    }

    pub fn toggle_expander(&mut self, key: &str) {
        if self.expanded_sections.contains(key) {
            self.expanded_sections.remove(key);
        } else {
            self.expanded_sections.insert(key.to_string());
        }
    }
}

pub struct DialogsView;

/// Pre-read data for the Settings dialog to avoid BorrowMutError during render.
#[derive(Debug, Clone)]
pub struct SettingsPreReadData {
    pub active_tab: SettingsTab,
    pub config: crate::config::config::AppConfig,
    pub action_pairs: Vec<(
        crate::core::action_registry::ActionKind,
        crate::core::action_registry::KeyCombination,
    )>,
    pub all_actions: Vec<(
        crate::core::action_registry::ActionKind,
        Option<crate::core::action_registry::KeyCombination>,
        bool,
    )>,
    pub ui_state: SettingsUiState,
    pub tag_counts: std::collections::HashMap<String, i64>,
    pub cached_icon_count: usize,
    pub disk_thumb_count: usize,
    pub disk_thumb_bytes: u64,
    pub gpu_thumb_cap: usize,
    pub ram_thumb_cap: usize,
    pub installed_fonts: Vec<String>,
    pub toolbar_new_folder: bool,
    pub toolbar_new_file: bool,
    pub toolbar_cut: bool,
    pub toolbar_copy: bool,
    pub toolbar_paste: bool,
    pub toolbar_rename: bool,
    pub toolbar_delete: bool,
    pub toolbar_details_view: bool,
    pub toolbar_grid_view: bool,
    pub toolbar_columns_view: bool,
    pub toolbar_preview_pane: bool,
    pub toolbar_info_pane: bool,
}

impl DialogsView {
    /// Pre-read settings data before rendering to avoid BorrowMutError.
    /// Must be called from the render method where self.state is accessible.
    pub fn pre_read_settings_data(
        state: &crate::app::AppState,
        cx: &mut Context<crate::app::AppWindow>,
    ) -> SettingsPreReadData {
        let config = state.settings.read(cx).config().clone();
        let action_pairs = state.action_registry.iter();
        let all_actions = state.action_registry.all_entries();
        let tb = &state.main_view.toolbar_customization;
        // Read tag counts from in-memory cache; refresh asynchronously when empty or >3s old
        // instead of executing synchronous SQLite queries at 120+ FPS inside render().
        let (tag_counts, needs_tag_refresh) = {
            if let Ok(mut guard) = state.cached_tag_counts.lock() {
                let expired = guard
                    .1
                    .map(|t| t.elapsed() > std::time::Duration::from_secs(3))
                    .unwrap_or(true);
                let trigger = expired && !guard.0;
                if trigger {
                    guard.0 = true;
                }
                (guard.2.clone(), trigger)
            } else {
                (std::collections::HashMap::new(), false)
            }
        };
        if needs_tag_refresh {
            let tag_service = state.tag_service.clone();
            let cache_arc = state.cached_tag_counts.clone();
            let weak = cx.weak_entity();
            let mut async_cx = cx.to_async();
            cx.foreground_executor()
                .spawn(async move {
                    let counts: std::collections::HashMap<String, i64> = async_cx
                        .background_executor()
                        .spawn(async move {
                            tag_service
                                .get_all_tags()
                                .unwrap_or_default()
                                .into_iter()
                                .collect()
                        })
                        .await;
                    if let Ok(mut guard) = cache_arc.lock() {
                        guard.0 = false;
                        guard.1 = Some(std::time::Instant::now());
                        guard.2 = counts;
                    }
                    let _ = weak.update(&mut async_cx, |_, cx| cx.notify());
                })
                .detach();
        }
        let cached_icon_count = state
            .icon_cache
            .lock()
            .map(|c| c.len())
            .unwrap_or(0);
        let ram_thumb_cap = config.experimental.thumbnail_cache_size_limit as usize;
        let gpu_thumb_cap = crate::ui::components::bounded_image_cache::gpu_cache_capacity_for_limit(
            config.experimental.thumbnail_cache_size_limit,
        );
        static INSTALLED_FONTS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
        let installed_fonts = INSTALLED_FONTS
            .get_or_init(|| {
                let mut names: Vec<String> = cx
                    .text_system()
                    .all_font_names()
                    .into_iter()
                    .filter(|n| !n.starts_with('@') && !n.starts_with('.'))
                    .collect();
                names.sort_by_key(|a| a.to_ascii_lowercase());
                names.dedup();
                names
            })
            .clone();

        SettingsPreReadData {
            active_tab: state.active_settings_tab,
            config,
            action_pairs,
            all_actions,
            ui_state: state.settings_ui.clone(),
            tag_counts,
            cached_icon_count,
            disk_thumb_count: state.settings_ui.disk_thumb_count,
            disk_thumb_bytes: state.settings_ui.disk_thumb_bytes,
            gpu_thumb_cap,
            ram_thumb_cap,
            installed_fonts,
            toolbar_new_folder: tb.is_visible("new_folder"),
            toolbar_new_file: tb.is_visible("new_file"),
            toolbar_cut: tb.is_visible("cut"),
            toolbar_copy: tb.is_visible("copy"),
            toolbar_paste: tb.is_visible("paste"),
            toolbar_rename: tb.is_visible("rename"),
            toolbar_delete: tb.is_visible("delete"),
            toolbar_details_view: tb.is_visible("details_view"),
            toolbar_grid_view: tb.is_visible("grid_view"),
            toolbar_columns_view: tb.is_visible("columns_view"),
            toolbar_preview_pane: tb.is_visible("preview_pane"),
            toolbar_info_pane: tb.is_visible("info_pane"),
        }
    }

    /// Pre-read settings data from an Entity<AppWindow> (for use in render methods).
    pub fn pre_read_settings_data_from_view(
        state: &crate::app::AppState,
        cx: &mut Context<crate::app::AppWindow>,
    ) -> SettingsPreReadData {
        Self::pre_read_settings_data(state, cx)
    }

    pub fn build(
        dialog: &DialogType,
        app_state: &crate::app_state::AppState,
        view: Entity<crate::app::AppWindow>,
        cx: &mut Context<crate::app::AppWindow>,
        _settings_data: Option<SettingsPreReadData>,
        mica_geo: Option<crate::wallpaper_mica::MicaGeo>,
    ) -> impl IntoElement {
        Self::build_with_submenu_progress(
            dialog,
            app_state,
            view,
            cx,
            _settings_data,
            mica_geo,
            1.0,
        )
    }

    pub fn build_with_submenu_progress(
        dialog: &DialogType,
        app_state: &crate::app_state::AppState,
        view: Entity<crate::app::AppWindow>,
        cx: &mut Context<crate::app::AppWindow>,
        _settings_data: Option<SettingsPreReadData>,
        mica_geo: Option<crate::wallpaper_mica::MicaGeo>,
        submenu_progress: f32,
    ) -> impl IntoElement {
        let content = match dialog {
            DialogType::Rename {
                item_index,
                current_name,
                input,
            } => Self::build_rename_dialog(*item_index, current_name, input, view.clone())
                .into_any_element(),
            DialogType::AddItem {
                is_folder,
                input,
            } => Self::build_add_item_dialog(*is_folder, input, view.clone())
                .into_any_element(),
            DialogType::SiblingDropdown {
                parent_path,
                siblings,
            } => Self::build_sibling_dropdown(parent_path, siblings, view.clone(), cx)
                .into_any_element(),
            DialogType::StatusCenter {
                active_operations,
                expanded,
                notifications,
                conflicts,
                active_filter,
                selected_index,
                ..
            } => Self::build_status_center(
                active_operations,
                expanded,
                notifications,
                conflicts,
                *active_filter,
                *selected_index,
                view.clone(),
            )
            .into_any_element(),
            DialogType::Dynamic { title, message } => {
                Self::build_dynamic_dialog(title, message, view.clone()).into_any_element()
            }
            DialogType::Properties { item } => {
                Self::build_item_properties_dialog(item, view.clone()).into_any_element()
            }
            DialogType::BulkRename {
                item_indices,
                preview_names,
                find_input,
                replace_input,
                focused_field,
                use_regex,
            } => Self::build_bulk_rename_dialog(
                item_indices,
                preview_names,
                find_input,
                replace_input,
                *focused_field,
                *use_regex,
                view.clone(),
            )
            .into_any_element(),
            DialogType::DiskUsage { state } => {
                Self::build_disk_usage_dialog(state, view.clone(), state.win_w, state.win_h)
                    .into_any_element()
            }
            DialogType::FileTools { state } => {
                Self::build_file_tools_dialog(state, view.clone()).into_any_element()
            }
            DialogType::HashChecker { state } => {
                Self::build_hash_checker_dialog(state, view.clone()).into_any_element()
            }
            DialogType::ContextMenu {
                item_index,
                position,
                has_selection,
                selected_path,
                selected_count,
                is_dir,
                open_submenu,
                selected_paths,
                current_dir,
                classic,
                classic_loading,
                classic_open,
                flip,
                expanded,
                max_h,
                win_w,
                win_h,
                scroll_offset,
                current_sort,
                current_group,
                is_pinned_to_sidebar,
                available_tags,
                item_tags,
            } => Self::build_context_menu_dialog(
                *item_index,
                *position,
                *has_selection,
                selected_path.clone(),
                *selected_count,
                *is_dir,
                *open_submenu,
                selected_paths.clone(),
                current_dir.clone(),
                classic.clone(),
                *classic_loading,
                classic_open.clone(),
                *flip,
                *expanded,
                *max_h,
                *win_w,
                *win_h,
                *scroll_offset,
                current_sort.clone(),
                *current_group,
                *is_pinned_to_sidebar,
                available_tags.clone(),
                item_tags.clone(),
                &app_state.settings,
                view.clone(),
                cx,
                mica_geo.clone(),
                submenu_progress,
            )
            .into_any_element(),
            DialogType::SidebarContextMenu {
                target,
                position,
                reorder_mode,
                hidden_sections,
                ..
            } => Self::build_sidebar_context_menu(
                target,
                *position,
                *reorder_mode,
                hidden_sections.clone(),
                view.clone(),
                cx,
            )
            .into_any_element(),
            DialogType::TabContextMenu {
                tab_index,
                position,
                tab_count,
                is_pinned,
                can_reopen_closed,
                other_windows,
            } => Self::build_tab_context_menu(
                *tab_index,
                *position,
                *tab_count,
                *is_pinned,
                *can_reopen_closed,
                other_windows.clone(),
                view.clone(),
            )
            .into_any_element(),
            DialogType::TabActionsDropdown {
                position,
                open_tabs,
                can_reopen_closed,
                is_dual_pane,
            } => Self::build_tab_actions_dropdown(
                *position,
                open_tabs.clone(),
                *can_reopen_closed,
                *is_dual_pane,
                view.clone(),
            )
            .into_any_element(),
            DialogType::ColumnVisibilityMenu { position } => {
                Self::build_column_visibility_menu(
                    *position,
                    app_state.active_view().column_visibility,
                    view.clone(),
                )
                .into_any_element()
            }
            DialogType::ToolbarCustomization => {
                Self::build_toolbar_customization_dialog(
                    &app_state.main_view.toolbar_customization,
                    view.clone(),
                )
                .into_any_element()
            }
            DialogType::CreateShortcut { state } => {
                Self::build_create_shortcut_dialog(state, view.clone()).into_any_element()
            }
            DialogType::ReorderSidebarItems => {
                Self::build_reorder_sidebar_items_dialog(view.clone()).into_any_element()
            }
            DialogType::CreateArchive { state } => {
                Self::build_create_archive_dialog(state, view.clone()).into_any_element()
            }
            DialogType::DecompressArchive { state } => {
                Self::build_decompress_archive_dialog(state, view.clone()).into_any_element()
            }
            DialogType::CustomProperties { state } => {
                Self::build_custom_properties_dialog(state, view.clone()).into_any_element()
            }
            DialogType::Conflict { state } => {
                let loc = app_state.localization.read(cx);
                Self::build_conflict_dialog(state, loc, view.clone()).into_any_element()
            }
            DialogType::ConfirmDelete { paths, permanent } => {
                let loc = app_state.localization.read(cx);
                Self::build_confirm_delete_dialog(paths, *permanent, loc, view.clone())
                    .into_any_element()
            }
            DialogType::ConnectRemote { input } => {
                let bookmarks = app_state
                    .settings
                    .read(cx)
                    .config
                    .remote_bookmarks
                    .clone();
                Self::build_connect_remote_dialog(input, &bookmarks, view.clone())
                    .into_any_element()
            }
            DialogType::WorkspaceSwitcher { input } => {
                let workspaces = app_state
                    .settings
                    .read(cx)
                    .config
                    .session
                    .saved_workspaces
                    .clone();
                Self::build_workspace_switcher_dialog(input, &workspaces, view.clone())
                    .into_any_element()
            }
            DialogType::LanShare {
                file_path,
                peer_input,
                pin_input,
                active_field,
                listen_port,
                listen_pin,
                status,
                busy,
            } => Self::build_lan_share_dialog(
                file_path.as_deref(),
                peer_input,
                pin_input,
                *active_field,
                *listen_port,
                listen_pin.as_deref(),
                status.as_deref(),
                *busy,
                view.clone(),
            )
            .into_any_element(),
            DialogType::FolderSync {
                left_dir,
                right_dir,
                report,
                summary,
                error,
                loading,
                syncing,
            } => Self::build_folder_sync_dialog(
                left_dir,
                right_dir,
                report.as_ref(),
                summary.as_ref(),
                error.as_deref(),
                *loading,
                *syncing,
                view.clone(),
            )
            .into_any_element(),
            DialogType::FileDiff {
                left_path,
                right_path,
                result,
                error,
                loading,
            } => Self::build_file_diff_dialog(
                left_path,
                right_path,
                result.as_ref(),
                error.as_deref(),
                *loading,
                view.clone(),
            )
            .into_any_element(),
            DialogType::RenameConflict {
                pane_focus,
                item_index,
                old_path,
                old_name,
                new_path,
                new_name,
                suggested_name,
                source_size,
                source_modified,
                source_is_dir,
                existing_size,
                existing_modified,
                existing_is_dir,
            } => Self::build_rename_conflict_dialog(
                *pane_focus,
                *item_index,
                old_path,
                old_name,
                new_path,
                new_name,
                suggested_name,
                *source_size,
                source_modified,
                *source_is_dir,
                *existing_size,
                existing_modified,
                *existing_is_dir,
                view.clone(),
            )
            .into_any_element(),
            DialogType::CloneRepo { state } => {
                Self::build_clone_repo_dialog(state, view.clone()).into_any_element()
            }
            DialogType::ZoomSlider {
                current_zoom,
                current_mode,
                is_locked,
                ..
            } => Self::build_zoom_slider(*current_zoom, *current_mode, *is_locked, view.clone(), cx)
                .into_any_element(),
            DialogType::RestoreCrashedSession {
                crash_count,
                last_path,
            } => Self::build_restore_crashed_session_dialog(*crash_count, last_path, view.clone())
                .into_any_element(),
            DialogType::UnhideSections { hidden_sections } => {
                Self::build_unhide_sections_dialog(hidden_sections, view.clone()).into_any_element()
            }
        };

        // Modal overlay
        let is_zoom = matches!(dialog, DialogType::ZoomSlider { .. });
        let is_self_framed = matches!(
            dialog,
            DialogType::DiskUsage { .. }
                | DialogType::FileTools { .. }
                | DialogType::HashChecker { .. }
        );
        let is_popup_menu = matches!(
            dialog,
            DialogType::ContextMenu { .. }
                | DialogType::TabContextMenu { .. }
                | DialogType::TabActionsDropdown { .. }
                | DialogType::SidebarContextMenu { .. }
                | DialogType::ColumnVisibilityMenu { .. }
                | DialogType::SiblingDropdown { .. }
                | DialogType::ZoomSlider { .. }
        );
        let v_overlay_close = view.clone();

        // For ZoomSlider, add drag handlers to the overlay so they capture
        // mouse events even when the pointer leaves the dialog.
        let mut overlay = div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center();

        if is_zoom {
            let thumb_travel_total = 120.0;
            let v_drag = view.clone();
            overlay = overlay
                .on_mouse_down(MouseButton::Left, {
                    let v = v_overlay_close.clone();
                    move |_, _, cx| {
                        // Only close on overlay background clicks (dialog container blocks propagation)
                        v.update(cx, |this, cx| this.close_dialog(cx));
                    }
                })
                .on_mouse_move(move |event, _win, cx| {
                    v_drag.update(cx, |this, cx| {
                        // Cancel file preview tooltip when mouse enters dialog area
                        this.stop_hover_timer(cx);
                        if let Some((start_y, initial_zoom)) = this.zoom_drag_start {
                            let current_y: f32 = event.position.y.into();
                            let delta_y = current_y - start_y;
                            let new_zoom =
                                (initial_zoom - delta_y / thumb_travel_total).clamp(0.0, 1.0);
                            this.set_zoom_level(new_zoom, cx);
                        }
                    });
                })
                .on_mouse_up(MouseButton::Left, move |_event, _win, cx| {
                    v_overlay_close.update(cx, |this, cx| {
                        this.end_zoom_drag(cx);
                    });
                });
        } else {
            if !is_popup_menu {
                // WinUI 3 ContentDialog Smoke backdrop
                overlay = overlay.bg(rgba(0x00000075u32));
            }
            overlay = overlay
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Left, {
                    let v = v_overlay_close.clone();
                    move |_, _, cx| {
                        v.update(cx, |this, cx| {
                            this.stop_hover_timer(cx);
                            this.close_dialog(cx);
                        });
                    }
                });
        }

        let mut container = div()
            // Stop clicks and scroll wheel events on the dialog itself from bubbling up to the overlay/background
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_scroll(|_, _, cx| cx.stop_propagation());

        if is_self_framed {
            container = container.w_full().h_full().p(px(0.0));
        } else if is_popup_menu {
            match dialog {
                DialogType::ContextMenu { .. } => {
                    // ContextMenu manages its own container div with BG_FLYOUT_MICA_RGBA
                    // and SURFACE_STROKE_FLYOUT_RGBA to avoid duplicate borders or opaque backplates
                }
                _ => {
                    let (abs_x, abs_y) = match dialog {
                        DialogType::TabContextMenu { position, .. }
                        | DialogType::TabActionsDropdown { position, .. }
                        | DialogType::ColumnVisibilityMenu { position } => {
                            (f32::from(position.x), f32::from(position.y))
                        }
                        DialogType::ZoomSlider { .. } => {
                            let win_w = mica_geo.as_ref().map_or(1000.0, |g| g.w);
                            let win_h = mica_geo.as_ref().map_or(700.0, |g| g.h);
                            (win_w - 10.0 - 180.0, win_h - 48.0 - 196.0)
                        }
                        DialogType::SidebarContextMenu { position, bottom_y, .. } => {
                            let y = if *bottom_y > 0.0 { f32::from(position.y) - *bottom_y } else { f32::from(position.y) };
                            (f32::from(position.x), y)
                        }
                        _ => (0.0, 0.0),
                    };
                    container = container
                        .rounded(px(8.0))
                        .overflow_hidden()
                        .border(px(1.0))
                        .border_color(rgba(UiConstants::SURFACE_STROKE_FLYOUT_RGBA))
                        .shadow_lg();
                    if let Some(ref geo) = mica_geo {
                        container = container
                            .child(
                                div().absolute().inset_0().overflow_hidden().child(
                                    img(geo.path.clone())
                                        .absolute()
                                        .left(px(geo.left - abs_x))
                                        .top(px(geo.top - abs_y))
                                        .w(px(geo.w))
                                        .h(px(geo.h)),
                                ),
                            )
                            .child(
                                div().absolute().inset_0().bg(rgba(0x202020E0)),
                            );
                    } else {
                        container = container.bg(rgb(UiConstants::BG_FLYOUT_MICA_RGB));
                    }
                }
            }
        } else {
            container = container
                .bg(rgb(0x1F1F1F))
                .border(px(1.0))
                .border_color(rgba(0xFFFFFF1Cu32))
                .rounded(px(8.0))
                .shadow_lg();
        }

        container = container.child(content);

        match dialog {
            DialogType::DiskUsage { .. }
            | DialogType::FileTools { .. }
            | DialogType::HashChecker { .. } => {
                // Self-framed full-viewport Fluent modals (avoid 400px default squish).
            }
            DialogType::ContextMenu { .. } => {
                // Pin wrapper to (0, 0) of overlay so `build_context_menu_dialog`'s
                // `.absolute().top(px(menu_top)).left(px(menu_left))` is window-relative
                // rather than offset from overlay's flex center.
                container = container.absolute().top_0().left_0();
            }
            DialogType::TabContextMenu { position, .. }
            | DialogType::TabActionsDropdown { position, .. }
            | DialogType::ColumnVisibilityMenu { position } => {
                container = container
                    .absolute()
                    .top(position.y)
                    .left(position.x)
                    .w(px(280.0));
            }
            DialogType::SidebarContextMenu {
                position, bottom_y, ..
            } => {
                if *bottom_y > 0.0 {
                    container = container
                        .absolute()
                        .bottom(px(*bottom_y + 4.0)) // +4px padding from edge
                        .left(position.x)
                        .w(px(280.0));
                } else {
                    container = container
                        .absolute()
                        .top(position.y)
                        .left(position.x)
                        .w(px(280.0));
                }
            }
            DialogType::ZoomSlider { .. } => {
                // Anchor to bottom-right clearly floating above the status bar with a 12px gap
                container = container
                    .absolute()
                    .bottom(px(48.0))
                    .right(px(10.0))
                    .w(px(180.0));
            }
            DialogType::StatusCenter { .. } => {
                container = container
                    .absolute()
                    .top(px(88.0))
                    .right(px(12.0))
                    .w(px(468.0))
                    .p(px(12.0));
            }
            DialogType::CustomProperties { state } => {
                container = container
                    .relative()
                    .left(px(state.dialog_offset.0))
                    .top(px(state.dialog_offset.1))
                    .p(px(0.0))
                    .overflow_hidden();
            }
            DialogType::DecompressArchive { .. } => {
                container = container.w(px(580.0)).p(px(0.0)).overflow_hidden();
            }
            DialogType::RenameConflict { .. }
            | DialogType::Conflict { .. }
            | DialogType::BulkRename { .. } => {
                container = container.w(px(540.0)).p(px(0.0)).overflow_hidden();
            }
            DialogType::FileDiff { .. } | DialogType::FolderSync { .. } => {
                container = container.w(px(880.0)).max_h(px(620.0)).p(px(0.0)).overflow_hidden();
            }
            DialogType::ConfirmDelete { .. }
            | DialogType::ConnectRemote { .. }
            | DialogType::LanShare { .. }
            | DialogType::WorkspaceSwitcher { .. } => {
                container = container.w(px(480.0)).p(px(0.0)).overflow_hidden();
            }
            DialogType::CreateArchive { .. } => {
                container = container.w(px(460.0)).p(px(UiConstants::PADDING_LARGE_RAW as f32));
            }
            _ => {
                container = container
                    .w(px(400.0))
                    .p(px(UiConstants::PADDING_LARGE_RAW as f32));
            }
        }

        overlay.child(container)
    }
}
