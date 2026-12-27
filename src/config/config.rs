use crate::core::path_util::FilesPath;
use crate::core::terminal_service::TerminalType;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

const CURRENT_CONFIG_VERSION: u32 = 2;

static CACHED_CONFIG: std::sync::OnceLock<parking_lot::Mutex<Option<AppConfig>>> =
    std::sync::OnceLock::new();

fn cached_config_slot() -> &'static parking_lot::Mutex<Option<AppConfig>> {
    CACHED_CONFIG.get_or_init(|| parking_lot::Mutex::new(None))
}

fn default_version() -> u32 {
    CURRENT_CONFIG_VERSION
}

fn default_true() -> bool {
    true
}

fn default_middle_click_folder_action() -> String {
    "new_tab".to_string()
}

fn default_middle_click_tab_action() -> String {
    "close_tab".to_string()
}

fn default_ctrl_click_folder_action() -> String {
    "select".to_string()
}

fn default_double_click_empty_action() -> String {
    "navigate_up".to_string()
}

fn default_mouse4_action() -> String {
    "navigate_back".to_string()
}

fn default_mouse5_action() -> String {
    "navigate_forward".to_string()
}

fn default_ctrl_wheel_action() -> String {
    "zoom".to_string()
}

fn default_shift_wheel_action() -> String {
    "scroll_horizontal".to_string()
}

/// Action & Mouse combination behaviors for the file view, mirroring `Files-community` action & folder settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ActionsConfig {
    /// When true, double-clicking empty space in the file view navigates up one level.
    #[serde(default = "default_true")]
    pub double_click_empty_space_go_up: bool,
    /// Action when double-clicking empty space: "navigate_up", "select_all", "new_folder", "none"
    #[serde(default = "default_double_click_empty_action")]
    pub double_click_empty_action: String,
    /// Open files with a single click instead of double-click
    pub open_files_with_single_click: bool,
    /// Open folders with a single click instead of double-click
    pub open_folders_with_single_click: bool,
    /// Navigate folders in Columns view with a single click (default true in Miller columns)
    #[serde(default = "default_true")]
    pub open_folders_in_columns_with_single_click: bool,
    /// Always open folders in a new tab on double-click
    pub open_folders_in_new_tab: bool,
    /// Select files and folders when hovering over them
    pub select_files_on_hover: bool,
    /// Scroll to previous folder when navigating up
    #[serde(default = "default_true")]
    pub scroll_to_previous_folder_when_navigating_up: bool,
    /// Middle-click on folder action: "new_tab", "new_pane", "new_window", "none"
    #[serde(default = "default_middle_click_folder_action")]
    pub middle_click_folder_action: String,
    /// Middle-click on tab action: "close_tab", "duplicate_tab", "pin_tab", "none"
    #[serde(default = "default_middle_click_tab_action")]
    pub middle_click_tab_action: String,
    /// Ctrl + Left-Click on folder action: "select" (toggle selection) or "new_tab"
    #[serde(default = "default_ctrl_click_folder_action")]
    pub ctrl_click_folder_action: String,
    /// Mouse 4 (XButton1 / Back button) action: "navigate_back", "navigate_up", "previous_tab", "none"
    #[serde(default = "default_mouse4_action")]
    pub mouse4_action: String,
    /// Mouse 5 (XButton2 / Forward button) action: "navigate_forward", "next_tab", "none"
    #[serde(default = "default_mouse5_action")]
    pub mouse5_action: String,
    /// Ctrl + Mouse Wheel action: "zoom", "cycle_view", "none"
    #[serde(default = "default_ctrl_wheel_action")]
    pub ctrl_wheel_action: String,
    /// Shift + Mouse Wheel action: "scroll_horizontal", "switch_tabs", "none"
    #[serde(default = "default_shift_wheel_action")]
    pub shift_wheel_action: String,
}

impl Default for ActionsConfig {
    fn default() -> Self {
        Self {
            double_click_empty_space_go_up: true,
            double_click_empty_action: default_double_click_empty_action(),
            open_files_with_single_click: false,
            open_folders_with_single_click: false,
            open_folders_in_columns_with_single_click: true,
            open_folders_in_new_tab: false,
            select_files_on_hover: false,
            scroll_to_previous_folder_when_navigating_up: true,
            middle_click_folder_action: default_middle_click_folder_action(),
            middle_click_tab_action: default_middle_click_tab_action(),
            ctrl_click_folder_action: default_ctrl_click_folder_action(),
            mouse4_action: default_mouse4_action(),
            mouse5_action: default_mouse5_action(),
            ctrl_wheel_action: default_ctrl_wheel_action(),
            shift_wheel_action: default_shift_wheel_action(),
        }
    }
}

/// Home Page Widgets visibility & expansion settings (`Files-community` `HomePage.xaml` / `GeneralPage.xaml`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct HomeWidgetsConfig {
    #[serde(default = "default_true")]
    pub show_quick_access: bool,
    #[serde(default = "default_true")]
    pub show_drives: bool,
    #[serde(default = "default_true")]
    pub show_network_locations: bool,
    #[serde(default = "default_true")]
    pub show_file_tags: bool,
    #[serde(default = "default_true")]
    pub show_recent_files: bool,
    #[serde(default = "default_true")]
    pub quick_access_expanded: bool,
    #[serde(default = "default_true")]
    pub drives_expanded: bool,
    #[serde(default = "default_true")]
    pub network_locations_expanded: bool,
    #[serde(default = "default_true")]
    pub file_tags_expanded: bool,
    #[serde(default = "default_true")]
    pub recent_files_expanded: bool,
}

impl Default for HomeWidgetsConfig {
    fn default() -> Self {
        Self {
            show_quick_access: true,
            show_drives: true,
            show_network_locations: true,
            show_file_tags: true,
            show_recent_files: true,
            quick_access_expanded: true,
            drives_expanded: true,
            network_locations_expanded: true,
            file_tags_expanded: true,
            recent_files_expanded: true,
        }
    }
}

/// Custom user-defined file tag definition (`Files-community` `TagsPage.xaml`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagDefinition {
    /// Stable identifier used by the tag manager (`tag_N`).
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub color: String,
}

impl Default for TagDefinition {
    fn default() -> Self {
        Self {
            id: "tag_default".to_string(),
            name: "Important".to_string(),
            color: "#0078D4".to_string(),
        }
    }
}

pub fn default_tag_definitions() -> Vec<TagDefinition> {
    vec![
        TagDefinition {
            id: "tag_1".to_string(),
            name: "Work".to_string(),
            color: "#E81123".to_string(),
        },
        TagDefinition {
            id: "tag_2".to_string(),
            name: "Personal".to_string(),
            color: "#107C10".to_string(),
        },
        TagDefinition {
            id: "tag_3".to_string(),
            name: "Important".to_string(),
            color: "#0078D4".to_string(),
        },
        TagDefinition {
            id: "tag_4".to_string(),
            name: "Documents".to_string(),
            color: "#FFB900".to_string(),
        },
        TagDefinition {
            id: "tag_5".to_string(),
            name: "Media".to_string(),
            color: "#881798".to_string(),
        },
        TagDefinition {
            id: "tag_6".to_string(),
            name: "Archive".to_string(),
            color: "#00B7C3".to_string(),
        },
    ]
}

/// DevTools & IDE integration settings (`Files-community` `DevToolsPage.xaml`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DevToolsConfig {
    /// When to display the Open in IDE button in Status Bar: "always", "git_only", "never"
    pub open_in_ide_visibility: String,
    /// Configured IDE display name (e.g., "VS Code", "Zed", "Cursor", "RustRover")
    pub ide_name: String,
    /// Configured IDE executable path or CLI alias (e.g., "code", "zed", "cursor")
    pub ide_path: String,
    /// GitHub connected account name (if connected)
    pub github_account: Option<String>,
    /// Show live FPS & frame-time telemetry badge
    pub show_fps_telemetry: bool,
}

impl Default for DevToolsConfig {
    fn default() -> Self {
        Self {
            open_in_ide_visibility: "git_only".to_string(),
            ide_name: "Visual Studio Code".to_string(),
            ide_path: "code".to_string(),
            github_account: None,
            show_fps_telemetry: false,
        }
    }
}

/// Serialized custom key/mouse binding overrides, keyed by `Debug` action name.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct KeyBindings {
    /// `{"ActionKind::Copy": "ctrl+c", ...}` — empty map means all defaults.
    #[serde(default)]
    pub bindings: std::collections::HashMap<String, String>,
}

/// Core application settings, persisted to disk.
/// Mirrors the functionality of Files.App settings storage.
/// Saved remote connection bookmark (`ForkLift 4` parity).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteBookmark {
    pub name: String,
    pub uri: String,
    #[serde(default)]
    pub username: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
#[allow(dead_code)]
pub struct AppConfig {
    #[serde(default = "default_version")]
    pub version: u32,
    /// User preferences for the file manager
    pub preferences: UserPreferences,
    /// Sidebar configuration (pinned locations, etc.)
    pub sidebar: SidebarConfig,
    /// View preferences (default view mode, sorting, etc.)
    pub view: ViewConfig,
    /// Per-folder layout preferences
    pub folder_preferences: HashMap<String, FolderPreferences>,
    /// Advanced/Experimental features
    pub experimental: ExperimentalConfig,
    /// Current session state (tabs, active tab, etc.)
    #[serde(default)]
    pub session: SessionConfig,
    /// Window size as (width, height) in pixels
    #[serde(default)]
    pub window_size: Option<(f32, f32)>,
    /// Whether the window was maximized
    #[serde(default)]
    pub window_maximized: bool,
    /// Window position as (x, y) in pixels
    #[serde(default)]
    pub window_position: Option<(f32, f32)>,
    /// Appearance preferences (theme, backdrop, fonts, chrome visibility)
    #[serde(default)]
    pub appearance: AppearanceConfig,
    /// Named virtual file collections / drop stacks (path strings per collection name)
    #[serde(default)]
    pub collections: HashMap<String, Vec<String>>,
    /// Saved remote server / cloud bucket bookmarks (credentials stored in OS Keychain)
    #[serde(default)]
    pub remote_bookmarks: Vec<RemoteBookmark>,
    /// Default terminal application preference
    #[serde(default)]
    pub terminal_app: TerminalType,
    /// Action & mouse combination behaviors for the file view
    #[serde(default)]
    pub actions: ActionsConfig,
    /// Keyboard & mouse shortcut override bindings
    #[serde(default)]
    pub action_bindings: Option<crate::core::action_registry::ActionRegistry>,
    /// Serialized custom key/mouse binding overrides, keyed by action name.
    #[serde(default)]
    pub keybindings: KeyBindings,
    /// Home page widgets visibility and expansion state
    #[serde(default)]
    pub home_widgets: HomeWidgetsConfig,
    /// User-defined file tags with colors
    #[serde(default = "default_tag_definitions")]
    pub tag_definitions: Vec<TagDefinition>,
    /// DevTools & IDE settings
    #[serde(default)]
    pub devtools: DevToolsConfig,
    /// Opt-in Spec 05 Semantic Search (DigUp) & IMDb X-Ray indexing settings
    #[serde(default)]
    pub search_indexing: SearchIndexingConfig,
}

/// Opt-in configuration for Spec 05 Multimodal Semantic Search & IMDb X-Ray character indexing.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchIndexingConfig {
    /// Disabled by default so idle RAM stays `< 80 MB` and zero ML runtimes initialize.
    pub enabled: bool,
    /// Enable IMDb X-Ray face detection & character timeline indexing on opt-in folders.
    pub xray_enabled: bool,
    /// Explicit folder allowlist opted in by the user.
    pub allowlist_folders: Vec<String>,
    /// Selected model override (`"auto"` chooses Tier A/B/C from `model_registry::recommend_tier`).
    pub tier_override: String,
    /// Preferred MRL embedding dimensions (`128`, `256`, `512`, `768`).
    pub mrl_dims: usize,
    /// Scene-change detection threshold passed to FFmpeg `select='gt(scene,T)'`.
    pub scene_threshold: f32,
}

impl Default for SearchIndexingConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            xray_enabled: false,
            allowlist_folders: Vec::new(),
            tier_override: "auto".to_string(),
            mrl_dims: 256,
            scene_threshold: 0.35,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceConfig {
    pub theme: String,
    pub mica_enabled: bool,
    #[serde(default = "default_font_family")]
    pub font_family: String,
    #[serde(default = "default_font_size")]
    pub font_size: f64,
    #[serde(default = "default_true")]
    pub mica_alt: bool,
    /// Transparent swapchain (vs Opaque).
    #[serde(default)]
    pub transparent_window: bool,
    /// Backdrop material: "mica_alt", "mica", "acrylic", "solid"
    #[serde(default = "default_backdrop_material")]
    pub backdrop_material: String,
    /// App theme preset name ("Default", "Cool Blue", "Emerald", "Amethyst", "Sunset Gold", "Crimson", "Slate", "Custom")
    #[serde(default = "default_theme_preset")]
    pub theme_preset: String,
    /// Backdrop tint opacity strength (0.0 ..= 1.0) for Mica / Mica Alt / Acrylic
    #[serde(default = "default_mica_tint_strength")]
    pub mica_tint_strength: f32,
    /// Optional custom accent hex color (e.g. "#0078D4")
    #[serde(default)]
    pub custom_accent_hex: Option<String>,
    /// Optional custom window surface hex color (e.g. "#191919")
    #[serde(default)]
    pub custom_surface_hex: Option<String>,
    /// Optional custom sidebar tint hex color (e.g. "#141414")
    #[serde(default)]
    pub custom_sidebar_hex: Option<String>,
    /// Card border opacity (0.0 ..= 0.25)
    #[serde(default = "default_card_border_opacity")]
    pub card_border_opacity: f32,
    /// Custom background image path
    pub background_image_path: Option<String>,
    /// Background image opacity (0.1 ..= 1.0)
    #[serde(default = "default_bg_opacity")]
    pub background_image_opacity: f32,
    /// Background image stretch fit ("fill", "fit", "stretch", "center")
    #[serde(default = "default_bg_fit")]
    pub background_image_fit: String,
    /// Background image vertical alignment ("top", "center", "bottom")
    #[serde(default = "default_bg_align")]
    pub background_image_v_align: String,
    /// Background image horizontal alignment ("left", "center", "right")
    #[serde(default = "default_bg_align")]
    pub background_image_h_align: String,
    /// Show tab actions button in tab bar
    #[serde(default = "default_true")]
    pub show_tab_actions: bool,
    /// Show Shelf pane toggle button in address bar
    #[serde(default = "default_true")]
    pub show_shelf_button: bool,
    /// Status Center button visibility: "always", "active_only", "never"
    #[serde(default = "default_status_center_visibility")]
    pub status_center_visibility: String,
    /// Show inner command bar ribbon above file view
    #[serde(default = "default_true")]
    pub show_toolbar: bool,
    /// Show bottom status bar
    #[serde(default = "default_true")]
    pub show_status_bar: bool,
    /// Show command labels alongside icons in the top ribbon toolbar
    #[serde(default = "default_true")]
    pub show_toolbar_labels: bool,
    /// Persisted custom toolbar button order (empty = default order).
    #[serde(default)]
    pub toolbar_button_order: Vec<String>,
    /// Persisted hidden toolbar button IDs.
    #[serde(default)]
    pub toolbar_hidden_buttons: Vec<String>,
}

fn default_font_family() -> String {
    "Segoe UI Variable Text".to_string()
}

fn default_backdrop_material() -> String {
    "mica_alt".to_string()
}

fn default_theme_preset() -> String {
    "Default".to_string()
}

fn default_mica_tint_strength() -> f32 {
    0.78
}

fn default_card_border_opacity() -> f32 {
    0.06
}

fn default_bg_opacity() -> f32 {
    0.35
}

fn default_bg_fit() -> String {
    "fill".to_string()
}

fn default_bg_align() -> String {
    "center".to_string()
}

fn default_status_center_visibility() -> String {
    "always".to_string()
}

fn default_context_menu_style() -> ContextMenuStyle {
    ContextMenuStyle::Files
}

fn default_font_size() -> f64 {
    13.0
}

impl Default for AppearanceConfig {
    fn default() -> Self {
        Self {
            theme: "system".to_string(),
            mica_enabled: true,
            font_family: default_font_family(),
            font_size: default_font_size(),
            mica_alt: true,
            transparent_window: false,
            backdrop_material: default_backdrop_material(),
            theme_preset: default_theme_preset(),
            mica_tint_strength: default_mica_tint_strength(),
            custom_accent_hex: None,
            custom_surface_hex: None,
            custom_sidebar_hex: None,
            card_border_opacity: default_card_border_opacity(),
            background_image_path: None,
            background_image_opacity: default_bg_opacity(),
            background_image_fit: default_bg_fit(),
            background_image_v_align: default_bg_align(),
            background_image_h_align: default_bg_align(),
            show_tab_actions: true,
            show_shelf_button: true,
            status_center_visibility: default_status_center_visibility(),
            show_toolbar: true,
            show_status_bar: true,
            show_toolbar_labels: true,
            toolbar_button_order: Vec::new(),
            toolbar_hidden_buttons: Vec::new(),
        }
    }
}

/// Right-click menu presentation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ContextMenuStyle {
    /// Files-like: compact rows with hover flyouts ("Show more options" ›).
    #[default]
    #[serde(rename = "files")]
    Files,
    /// All classic shell items inlined below the app rows (no hover needed).
    #[serde(rename = "expanded")]
    Expanded,
    /// The native Windows classic menu popup (full shell extensions as-is).
    #[serde(rename = "classic")]
    WindowsClassic,
}

impl ContextMenuStyle {
    #[allow(clippy::should_implement_trait)]
    pub fn from_str(s: &str) -> Self {
        match s {
            "expanded" => Self::Expanded,
            "classic" => Self::WindowsClassic,
            _ => Self::Files,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Files => "files",
            Self::Expanded => "expanded",
            Self::WindowsClassic => "classic",
        }
    }
}

fn default_date_format() -> String {
    "application".to_string()
}

fn default_delete_confirmation_policy() -> String {
    "always".to_string()
}

fn default_size_unit_format() -> String {
    "binary".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UserPreferences {
    pub show_hidden_files: bool,
    pub show_dot_files: bool,
    pub show_file_extensions: bool,
    pub show_system_files: bool,
    pub show_alternate_data_streams: bool,
    #[serde(default = "default_true")]
    pub show_thumbnails: bool,
    pub show_checkboxes_when_selecting: bool,
    pub confirm_delete: bool,
    /// Delete confirmation policy: "always", "permanent_only", "never"
    #[serde(default = "default_delete_confirmation_policy")]
    pub delete_confirmation_policy: String,
    #[serde(default = "default_true")]
    pub show_file_extension_warning: bool,
    pub use_trash: bool, // Send deleted files to recycle bin
    pub locale: String,
    /// Date format style: "application" (relative), "system" (YYYY-MM-DD HH:MM), "iso8601", "universal"
    #[serde(default = "default_date_format")]
    pub date_format: String,
    /// Size unit format: "binary" (KiB/MiB/GiB), "decimal" (KB/MB/GB), "bytes"
    #[serde(default = "default_size_unit_format")]
    pub size_unit_format: String,
    /// Right-click menu presentation ("files" | "expanded" | "classic").
    #[serde(default = "default_context_menu_style")]
    pub context_menu_style: ContextMenuStyle,
    /// Move shell extensions into an overflow submenu
    #[serde(default = "default_true")]
    pub move_shell_extensions_to_submenu: bool,
    /// Context menu item visibility toggles (Files-community GeneralPage.xaml parity)
    #[serde(default = "default_true")]
    pub ctx_show_open_in_new_tab: bool,
    #[serde(default = "default_true")]
    pub ctx_show_open_in_new_window: bool,
    #[serde(default = "default_true")]
    pub ctx_show_open_in_new_pane: bool,
    #[serde(default = "default_true")]
    pub ctx_show_copy_path: bool,
    #[serde(default = "default_true")]
    pub ctx_show_create_folder_with_selection: bool,
    #[serde(default = "default_true")]
    pub ctx_show_create_shortcut: bool,
    #[serde(default = "default_true")]
    pub ctx_show_pin_to_sidebar: bool,
    #[serde(default = "default_true")]
    pub ctx_show_compression_options: bool,
    #[serde(default = "default_true")]
    pub ctx_show_send_to: bool,
    #[serde(default = "default_true")]
    pub ctx_show_open_terminal: bool,
    #[serde(default = "default_true")]
    pub ctx_show_edit_tags: bool,
    /// Enable smooth spring scrolling in file views and sidebar
    #[serde(default = "default_true")]
    pub enable_smooth_scrolling: bool,
    /// Reverse mouse wheel direction when scrolling tabs
    pub reverse_tab_scroll_direction: bool,
    /// Show informative tooltips with shortcuts when hovering over buttons and commands
    #[serde(default = "default_true")]
    pub show_button_tooltips: bool,
    /// When true, revert back to the original Windows classic Properties dialog instead of the modern redesigned Files properties panel.
    #[serde(default)]
    pub use_classic_properties_dialog: bool,
    /// When true, open the modern Properties panel in a separate OS window instead of an in-app overlay.
    #[serde(default)]
    pub open_properties_in_separate_window: bool,
    /// When true, automatically request UAC elevation on launch so protected/admin folders
    /// and files are accessible once for the entire app session.
    #[serde(default)]
    pub always_run_as_admin: bool,
    /// User-defined folder aliases (`@work` -> `C:\Projects\Work`) for Omnibar quick jump.
    #[serde(default)]
    pub folder_aliases: std::collections::HashMap<String, String>,
    /// Show subtle file age color dots next to modified dates in Details view.
    #[serde(default)]
    pub show_age_indicators: bool,
    /// Show a floating XYplorer-style hover box preview card when hovering files.
    #[serde(default)]
    pub show_hover_preview: bool,
    /// Keybinding profile (`standard`, `vim`, or `orthodox`).
    #[serde(default)]
    pub keybinding_profile: KeybindingProfile,
    /// Tint filenames by extension category in Details view.
    #[serde(default)]
    pub color_filter_extensions: bool,
    /// User-defined shell/script hooks for context menu actions and Inspector rows.
    #[serde(default)]
    pub custom_hooks: Vec<files_core::hooks::CustomHook>,
}

/// Keyboard interaction profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeybindingProfile {
    #[default]
    Standard,
    Vim,
    Orthodox,
}

impl Default for UserPreferences {
    fn default() -> Self {
        Self {
            show_hidden_files: false,
            show_dot_files: false,
            show_file_extensions: true,
            show_system_files: false,
            show_alternate_data_streams: false,
            show_thumbnails: true,
            show_checkboxes_when_selecting: false,
            confirm_delete: true,
            delete_confirmation_policy: default_delete_confirmation_policy(),
            show_file_extension_warning: true,
            use_trash: true,
            locale: "en".to_string(),
            date_format: default_date_format(),
            size_unit_format: default_size_unit_format(),
            context_menu_style: ContextMenuStyle::Files,
            move_shell_extensions_to_submenu: true,
            ctx_show_open_in_new_tab: true,
            ctx_show_open_in_new_window: true,
            ctx_show_open_in_new_pane: true,
            ctx_show_copy_path: true,
            ctx_show_create_folder_with_selection: true,
            ctx_show_create_shortcut: true,
            ctx_show_pin_to_sidebar: true,
            ctx_show_compression_options: true,
            ctx_show_send_to: true,
            ctx_show_open_terminal: true,
            ctx_show_edit_tags: true,
            enable_smooth_scrolling: true,
            reverse_tab_scroll_direction: false,
            show_button_tooltips: true,
            use_classic_properties_dialog: false,
            open_properties_in_separate_window: false,
            always_run_as_admin: false,
            folder_aliases: std::collections::HashMap::new(),
            show_age_indicators: false,
            show_hover_preview: false,
            color_filter_extensions: false,
            keybinding_profile: KeybindingProfile::Standard,
            custom_hooks: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
#[allow(dead_code)]
pub struct SidebarConfig {
    pub pinned_locations: Vec<String>,
    /// Persisted sidebar visibility (whether sidebar is shown or hidden)
    #[serde(default = "default_true")]
    pub sidebar_visible: bool,
    /// Persisted sidebar compact/collapsed state (icon-only mode)
    #[serde(default)]
    pub sidebar_collapsed: bool,
    /// Persisted expanded folder paths in the sidebar tree
    #[serde(default)]
    pub expanded_paths: Vec<String>,
    /// Normalized paths of Windows Explorer Quick Access pins explicitly unpinned by the user
    #[serde(default)]
    pub unpinned_explorer_locations: Vec<String>,
    /// Persisted sidebar width in pixels (None = use default)
    #[serde(default)]
    pub sidebar_width: Option<f32>,
    /// Persisted section display order (list of SectionId names, e.g. "Favorites", "Libraries", ...)
    /// None = use default order from build_all_sections()
    #[serde(default)]
    pub section_order: Option<Vec<String>>,
    /// List of SectionId names that are hidden
    #[serde(default)]
    pub hidden_sections: Option<Vec<String>>,
    /// Persisted collapsed state of sections (SectionId -> collapsed bool)
    #[serde(default)]
    pub section_collapsed: Option<std::collections::HashMap<String, bool>>,
    /// Persisted item order within each section (SectionId -> ordered item keys)
    #[serde(default)]
    pub section_item_order: std::collections::HashMap<String, Vec<String>>,
}

impl Default for SidebarConfig {
    fn default() -> Self {
        Self {
            pinned_locations: Vec::new(),
            sidebar_visible: true,
            sidebar_collapsed: false,
            expanded_paths: Vec::new(),
            unpinned_explorer_locations: Vec::new(),
            sidebar_width: None,
            section_order: None,
            hidden_sections: None,
            section_collapsed: None,
            section_item_order: std::collections::HashMap::new(),
        }
    }
}

fn default_sort_priority() -> String {
    "folders_first".to_string()
}

fn default_group_date_unit() -> String {
    "month".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
#[allow(dead_code)]
pub struct ViewConfig {
    pub default_view_mode: ViewMode,
    pub last_view_mode: ViewMode,
    pub last_zoom_level: f32,
    pub sort_by: SortBy,
    pub sort_ascending: bool,
    pub folder_on_top: bool,
    /// Sort priority: "folders_first", "files_first", "together"
    #[serde(default = "default_sort_priority")]
    pub sort_priority: String,
    pub group_by: GroupColumn,
    #[serde(default = "default_true")]
    pub group_ascending: bool,
    /// Group by date unit: "year", "month", "day"
    #[serde(default = "default_group_date_unit")]
    pub group_by_date_unit: String,
    /// Sync folder layout/sort preferences across all directories
    pub sync_folder_preferences: bool,
    /// Adaptive layout mode (automatically switches between Details and Grid based on content)
    pub adaptive_layout_enabled: bool,
    /// Auto-fit columns in Details layout
    #[serde(default = "default_true")]
    pub auto_size_columns: bool,
    /// Calculate folder sizes in background
    #[serde(default = "default_true")]
    pub calculate_folder_sizes: bool,
    /// Index folder sizes across all local drives once into a persistent hashed cache and update incrementally
    #[serde(default)]
    pub index_all_drives_folder_sizes: bool,
    /// Default column visibility in Details view
    #[serde(default = "default_true")]
    pub show_date_column: bool,
    pub show_date_created_column: bool,
    #[serde(default = "default_true")]
    pub show_type_column: bool,
    #[serde(default = "default_true")]
    pub show_size_column: bool,
    #[serde(default = "default_true")]
    pub show_tag_column: bool,
    pub always_open_dual_pane_in_new_tab: bool,
}

impl Default for ViewConfig {
    fn default() -> Self {
        Self {
            default_view_mode: ViewMode::Details,
            last_view_mode: ViewMode::Details,
            last_zoom_level: 0.25,
            sort_by: SortBy::Name,
            sort_ascending: true,
            folder_on_top: true,
            sort_priority: default_sort_priority(),
            group_by: GroupColumn::None,
            group_ascending: true,
            group_by_date_unit: default_group_date_unit(),
            sync_folder_preferences: false,
            adaptive_layout_enabled: false,
            auto_size_columns: true,
            calculate_folder_sizes: true,
            index_all_drives_folder_sizes: false,
            show_date_column: true,
            show_date_created_column: false,
            show_type_column: true,
            show_size_column: true,
            show_tag_column: true,
            always_open_dual_pane_in_new_tab: false,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
#[allow(dead_code)]
pub enum ViewMode {
    #[default]
    List,
    Cards,
    Grid,
    Details,
    Columns,
    Tree,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
#[allow(dead_code)]
pub enum SortBy {
    #[default]
    Name,
    DateModified,
    DateCreated,
    Size,
    Type,
    /// Sort by first tag alphabetically, untagged items sort last
    Tag,
}

/// Group column options for organizing files into collapsible groups
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
#[allow(dead_code)]
pub enum GroupColumn {
    /// No grouping (default)
    #[default]
    None,
    /// Group by first letter of name (A, B, C, ...)
    Name,
    /// Group by date modified (Today, Yesterday, This Week, Earlier...)
    DateModified,
    /// Group by date created
    DateCreated,
    /// Group by size ranges (Tiny, Small, Medium, Large, Huge)
    Size,
    /// Group by file type (Documents, Images, Videos, Music, etc.)
    FileType,
    /// Group by sync status
    SyncStatus,
    /// Group by first tag alphabetically, untagged items in "Untagged" group
    Tag,
}

impl GroupColumn {
    #[allow(non_upper_case_globals)]
    pub const Type: Self = Self::FileType;

    pub fn display_name(&self) -> &'static str {
        match self {
            GroupColumn::None => "None",
            GroupColumn::Name => "Name",
            GroupColumn::DateModified => "Date modified",
            GroupColumn::DateCreated => "Date created",
            GroupColumn::Size => "Size",
            GroupColumn::FileType => "Type",
            GroupColumn::SyncStatus => "Sync status",
            GroupColumn::Tag => "File tag",
        }
    }
}

pub type GroupBy = GroupColumn;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FolderPreferences {
    pub view_mode: ViewMode,
    pub zoom_level: f32,
    pub sort_by: SortBy,
    pub sort_ascending: bool,
    pub folder_on_top: bool,
    #[serde(default)]
    pub files_first: bool,
    pub group_by: GroupColumn,
    #[serde(default = "default_true")]
    pub group_ascending: bool,
    /// Whether `view_mode` and `zoom_level` were explicitly locked for this folder.
    /// `false` when only per-folder sort or grouping preferences were saved.
    #[serde(default = "default_true")]
    pub view_locked: bool,
}

impl Default for FolderPreferences {
    fn default() -> Self {
        Self {
            view_mode: ViewMode::Details,
            zoom_level: 0.25,
            sort_by: SortBy::default(),
            sort_ascending: true,
            folder_on_top: true,
            files_first: false,
            group_by: GroupColumn::default(),
            group_ascending: true,
            view_locked: false,
        }
    }
}

fn default_cache_limit() -> u32 {
    8192
}

fn default_render_backend() -> String {
    "auto".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
#[allow(dead_code)]
pub struct ExperimentalConfig {
    #[serde(default = "default_true")]
    pub enable_preview_pane: bool,
    #[serde(default = "default_true")]
    pub enable_tabs: bool,
    pub open_on_windows_startup: bool,
    pub leave_app_running_in_background: bool,
    pub show_system_tray_icon: bool,
    pub set_as_default_file_manager: bool,
    pub replace_open_file_dialog: bool,
    #[serde(default = "default_true")]
    pub enable_thumbnail_cache: bool,
    #[serde(default = "default_cache_limit")]
    pub thumbnail_cache_size_limit: u32,
    pub show_flatten_options: bool,
    /// Preferred GPU / render backend: "auto", "cpu", "igpu", "dgpu"
    #[serde(default = "default_render_backend")]
    pub render_backend: String,
    /// Verify copied files with CRC32 read-back check
    #[serde(default)]
    pub verify_copied_files: bool,
    /// Optional copy speed limit in MB/s (0 = unlimited)
    #[serde(default)]
    pub copy_speed_limit_mbps: u32,
    /// Trigger mode for Filee-style local file tools: "both", "radial", or "context"
    #[serde(default = "default_file_tools_trigger_mode")]
    pub file_tools_trigger_mode: String,
}

fn default_file_tools_trigger_mode() -> String {
    "both".to_string()
}

impl Default for ExperimentalConfig {
    fn default() -> Self {
        Self {
            enable_preview_pane: true,
            enable_tabs: true,
            open_on_windows_startup: false,
            leave_app_running_in_background: false,
            show_system_tray_icon: false,
            set_as_default_file_manager: false,
            replace_open_file_dialog: false,
            enable_thumbnail_cache: true,
            thumbnail_cache_size_limit: default_cache_limit(),
            show_flatten_options: false,
            render_backend: default_render_backend(),
            verify_copied_files: false,
            copy_speed_limit_mbps: 0,
            file_tools_trigger_mode: default_file_tools_trigger_mode(),
        }
    }
}

fn default_startup_mode() -> String {
    "continue_session".to_string()
}

fn default_startup_pages() -> Vec<String> {
    vec!["Home".to_string()]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionConfig {
    pub open_tabs: Vec<TabSession>,
    pub active_tab_index: usize,
    /// Pane layout: "single", "horizontal", or "vertical"
    #[serde(default = "default_pane_layout")]
    pub pane_layout: String,
    /// Active pane: "primary" or "secondary"
    #[serde(default = "default_active_pane")]
    pub active_pane: String,
    /// Cycle tabs in most-recently-used order (like Alt+Tab) instead of sequential
    #[serde(default)]
    pub mru_tab_cycle: bool,
    /// Startup behavior: "new_tab", "continue_session", "specific_pages"
    #[serde(default = "default_startup_mode")]
    pub startup_mode: String,
    /// Specific pages to open when startup_mode == "specific_pages"
    #[serde(default = "default_startup_pages")]
    pub startup_pages: Vec<String>,
    /// Open new tabs in existing instance
    #[serde(default = "default_true")]
    pub open_tab_in_existing_instance: bool,
    /// Always switch to newly opened tab
    #[serde(default = "default_true")]
    pub always_switch_to_new_tab: bool,
    /// Recently accessed folder paths (Home > Recent).
    #[serde(default)]
    pub recent_paths: Vec<String>,
    /// Named saved workspaces (tabs + dual-pane layout snapshots).
    #[serde(default)]
    pub saved_workspaces: Vec<NamedWorkspace>,
}

impl Default for SessionConfig {
    fn default() -> Self {
        Self {
            open_tabs: Vec::new(),
            active_tab_index: 0,
            pane_layout: default_pane_layout(),
            active_pane: default_active_pane(),
            mru_tab_cycle: false,
            startup_mode: default_startup_mode(),
            startup_pages: vec!["Home".to_string()],
            open_tab_in_existing_instance: true,
            always_switch_to_new_tab: true,
            recent_paths: Vec::new(),
            saved_workspaces: Vec::new(),
        }
    }
}

fn default_pane_layout() -> String {
    "single".to_string()
}

fn default_active_pane() -> String {
    "primary".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct TabSession {
    pub path: String,
    pub view_mode: ViewMode,
    #[serde(default)]
    pub zoom_level: f32,
    #[serde(default)]
    pub secondary_pane_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct NamedWorkspace {
    pub name: String,
    pub tabs: Vec<TabSession>,
    pub active_tab_index: usize,
    pub pane_layout: String,
    pub active_pane: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            version: default_version(),
            preferences: UserPreferences::default(),
            sidebar: SidebarConfig::default(),
            view: ViewConfig::default(),
            folder_preferences: HashMap::new(),
            experimental: ExperimentalConfig::default(),
            actions: ActionsConfig::default(),
            session: SessionConfig::default(),
            appearance: AppearanceConfig::default(),
            collections: HashMap::new(),
            remote_bookmarks: Vec::new(),
            terminal_app: TerminalType::default(),
            action_bindings: None,
            keybindings: KeyBindings::default(),
            home_widgets: HomeWidgetsConfig::default(),
            tag_definitions: default_tag_definitions(),
            devtools: DevToolsConfig::default(),
            search_indexing: SearchIndexingConfig::default(),
            window_size: Some((1280.0, 800.0)),
            window_maximized: true,
            window_position: None,
        }
    }
}

#[allow(dead_code)]
impl AppConfig {
    /// Returns the path to the config file (`<exe_dir>/config/settings.json` in portable mode,
    /// otherwise inside the user's OS config directory).
    pub fn config_path() -> PathBuf {
        if let Some(root) = files_core::portable::portable_root() {
            return root.join("config").join("settings.json");
        }
        if let Some(cfg_dir) = dirs::config_dir() {
            cfg_dir.join("files-rs").join("Files-Rust").join("config").join("settings.json")
        } else {
            PathBuf::from("settings.json")
        }
    }

    /// Returns the layout, sorting, and grouping preferences for a specific folder.
    pub fn get_folder_preferences(&self, path: &FilesPath) -> FolderPreferences {
        let global_folders_first = self.view.sort_priority == "folders_first"
            || (self.view.folder_on_top
                && self.view.sort_priority != "files_first"
                && self.view.sort_priority != "together");
        let global_files_first = self.view.sort_priority == "files_first";

        if self.view.sync_folder_preferences {
            return FolderPreferences {
                view_mode: self.view.default_view_mode,
                zoom_level: self.view.last_zoom_level,
                sort_by: self.view.sort_by.clone(),
                sort_ascending: self.view.sort_ascending,
                folder_on_top: global_folders_first,
                files_first: global_files_first,
                group_by: self.view.group_by,
                group_ascending: true,
                view_locked: false,
            };
        }
        let key = path.to_string_lossy().into_owned();
        self.folder_preferences
            .get(&key)
            .cloned()
            .unwrap_or_else(|| FolderPreferences {
                view_mode: self.view.last_view_mode,
                zoom_level: self.view.last_zoom_level,
                sort_by: self.view.sort_by.clone(),
                sort_ascending: self.view.sort_ascending,
                folder_on_top: global_folders_first,
                files_first: global_files_first,
                group_by: self.view.group_by,
                group_ascending: true,
                view_locked: false,
            })
    }

    /// Save layout preferences for a specific folder.
    pub fn set_folder_preferences(&mut self, path: &FilesPath, prefs: FolderPreferences) {
        let key = path.to_string_lossy().into_owned();
        self.folder_preferences.insert(key, prefs);
    }

    /// Persist sort and grouping changes either globally (when `sync_folder_preferences`
    /// is enabled or outside a real directory) or specifically for `path` without altering
    /// unrelated folders' defaults.
    #[allow(clippy::too_many_arguments)]
    pub fn update_folder_sort_and_group(
        &mut self,
        path: &FilesPath,
        is_directory: bool,
        view_mode: ViewMode,
        zoom_level: f32,
        sort_by: SortBy,
        sort_ascending: bool,
        folder_on_top: bool,
        files_first: bool,
        group_by: GroupColumn,
        group_ascending: bool,
        view_locked: bool,
    ) {
        if self.view.sync_folder_preferences || !is_directory {
            self.view.sort_by = sort_by;
            self.view.sort_ascending = sort_ascending;
            self.view.folder_on_top = folder_on_top;
            self.view.sort_priority = if folder_on_top {
                "folders_first".to_string()
            } else if files_first {
                "files_first".to_string()
            } else {
                "together".to_string()
            };
            self.view.group_by = group_by;
        } else {
            let mut prefs = self.get_folder_preferences(path);
            if !prefs.view_locked && !view_locked {
                prefs.view_mode = view_mode;
                prefs.zoom_level = zoom_level;
            }
            prefs.view_locked = prefs.view_locked || view_locked;
            prefs.sort_by = sort_by;
            prefs.sort_ascending = sort_ascending;
            prefs.folder_on_top = folder_on_top;
            prefs.files_first = files_first;
            prefs.group_by = group_by;
            prefs.group_ascending = group_ascending;
            self.set_folder_preferences(path, prefs);
        }
    }

    /// Remove saved layout preferences for a specific folder (unlocking it).
    pub fn remove_folder_preferences(&mut self, path: &FilesPath) {
        let key = path.to_string_lossy().into_owned();
        self.folder_preferences.remove(&key);
    }

    /// Check if a specific folder has saved preferences.
    pub fn has_folder_preferences(&self, path: &FilesPath) -> bool {
        let key = path.to_string_lossy().into_owned();
        self.folder_preferences.contains_key(&key)
    }

    /// Check whether a specific folder explicitly locked its `view_mode` and `zoom_level`.
    pub fn is_folder_view_locked(&self, path: &FilesPath) -> bool {
        if self.view.sync_folder_preferences {
            return false;
        }
        let key = path.to_string_lossy().into_owned();
        self.folder_preferences
            .get(&key)
            .is_some_and(|prefs| prefs.view_locked)
    }

    /// Return an in-memory cached snapshot of `AppConfig`, loading from disk only once.
    pub fn load_cached() -> Self {
        if let Some(cfg) = cached_config_slot().lock().clone() {
            return cfg;
        }
        Self::load()
    }

    /// Load settings from disk, or return default if not found.
    pub fn load() -> Self {
        let path = Self::config_path();
        if path.exists() {
            match fs::read_to_string(&path) {
                Ok(contents) => match serde_json::from_str::<serde_json::Value>(&contents) {
                    Ok(mut value) => {
                        let version = value
                            .get("version")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(0) as u32;

                        if version < CURRENT_CONFIG_VERSION {
                            tracing::info!(
                                "Migrating config from version {} to {}",
                                version,
                                CURRENT_CONFIG_VERSION
                            );
                            Self::migrate(&mut value, version);
                        }

                        match serde_json::from_value::<AppConfig>(value) {
                            Ok(mut config) => {
                                if let Some(ref mut reg) = config.action_bindings {
                                    reg.rebuild_cache();
                                }
                                tracing::info!("Loaded settings from {:?}", path);
                                *cached_config_slot().lock() = Some(config.clone());
                                return config;
                            }
                            Err(e) => {
                                tracing::warn!(
                                    "Failed to deserialize settings JSON ({}). Backing up and using defaults.",
                                    e
                                );
                                Self::backup_corrupt_config(&path);
                            }
                        }
                    }
                    Err(e) => {
                        tracing::warn!(
                            "Failed to parse settings JSON ({}). Backing up and using defaults.",
                            e
                        );
                        Self::backup_corrupt_config(&path);
                    }
                },
                Err(e) => {
                    tracing::warn!("Failed to read settings file {:?}: {}", path, e);
                }
            }
        }

        tracing::info!("Using default settings.");
        let config = Self::default();
        *cached_config_slot().lock() = Some(config.clone());
        config
    }

    fn backup_corrupt_config(path: &std::path::Path) {
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let bak_name = format!("settings.json.bak.{}", ts);
        let bak_path = path.with_file_name(bak_name);
        if let Err(e) = fs::copy(path, &bak_path) {
            tracing::warn!("Failed to back up corrupt config to {:?}: {}", bak_path, e);
        } else {
            tracing::info!("Backed up corrupt settings to {:?}", bak_path);
        }
    }

    /// Perform migrations for different versions.
    fn migrate(value: &mut serde_json::Value, from_version: u32) {
        if from_version < CURRENT_CONFIG_VERSION
            && let Some(obj) = value.as_object_mut() {
                obj.insert(
                    "version".to_string(),
                    serde_json::json!(CURRENT_CONFIG_VERSION),
                );
            }
    }

    /// Save current settings to disk atomically.
    pub fn save(&self) -> Result<(), Box<dyn std::error::Error>> {
        *cached_config_slot().lock() = Some(self.clone());
        let path = Self::config_path();
        let json = serde_json::to_string_pretty(self)?;

        #[cfg(not(test))]
        {
            static WRITER_TX: std::sync::OnceLock<
                std::sync::mpsc::Sender<(PathBuf, String)>,
            > = std::sync::OnceLock::new();
            let tx = WRITER_TX.get_or_init(|| {
                let (tx, rx) = std::sync::mpsc::channel::<(PathBuf, String)>();
                let _ = std::thread::Builder::new()
                    .name("files-rs-config-writer".to_string())
                    .spawn(move || {
                        while let Ok(mut latest) = rx.recv() {
                            // Coalesce rapid back-to-back writes so only the newest snapshot hits disk.
                            while let Ok(newer) = rx.try_recv() {
                                latest = newer;
                            }
                            if let Err(e) = Self::write_atomic(&latest.0, &latest.1) {
                                tracing::warn!("Background settings save failed: {e}");
                            }
                        }
                    });
                tx
            });
            if tx.send((path.clone(), json.clone())).is_ok() {
                return Ok(());
            }
        }

        Self::write_atomic(&path, &json)
    }

    fn write_atomic(path: &PathBuf, json: &str) -> Result<(), Box<dyn std::error::Error>> {
        use std::io::Write;
        static SAVE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }

        let seq = SAVE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp_name = format!("settings.{}.{}.tmp", std::process::id(), seq);
        let tmp_path = path.with_file_name(tmp_name);

        let write_res = (|| -> std::io::Result<()> {
            let mut file = fs::File::create(&tmp_path)?;
            file.write_all(json.as_bytes())?;
            file.sync_all()?;
            Ok(())
        })();
        if let Err(e) = write_res {
            let _ = fs::remove_file(&tmp_path);
            return Err(Box::new(e));
        }

        let mut last_err = None;
        for attempt in 0..3 {
            match fs::rename(&tmp_path, path) {
                Ok(()) => {
                    tracing::info!("Settings saved to {:?}", path);
                    return Ok(());
                }
                Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied && attempt < 2 => {
                    last_err = Some(e);
                    std::thread::sleep(std::time::Duration::from_millis(15));
                }
                Err(e) => {
                    last_err = Some(e);
                    break;
                }
            }
        }
        let _ = fs::remove_file(&tmp_path);
        Err(Box::new(last_err.unwrap_or_else(|| {
            std::io::Error::other("rename failed")
        })))
    }

    /// Export settings to a specified backup path.
    pub fn export_to(&self, dest: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)?;
        fs::write(dest, json)?;
        Ok(())
    }
}

#[cfg(test)]
mod folder_preferences_tests {
    use super::*;

    #[test]
    fn test_per_folder_sort_and_group_isolated_from_other_folders() {
        let mut cfg = AppConfig::default();
        assert!(!cfg.view.sync_folder_preferences);

        let downloads = FilesPath::from(r"C:\Users\demo\Downloads");
        let documents = FilesPath::from(r"C:\Users\demo\Documents");

        cfg.update_folder_sort_and_group(
            &downloads,
            true,
            ViewMode::Grid,
            0.5,
            SortBy::DateModified,
            false,
            false,
            true,
            GroupColumn::FileType,
            false,
            false,
        );

        // Downloads keeps its custom sort and grouping without locking view_mode/zoom
        let dl = cfg.get_folder_preferences(&downloads);
        assert_eq!(dl.sort_by, SortBy::DateModified);
        assert!(!dl.sort_ascending);
        assert!(!dl.folder_on_top);
        assert!(dl.files_first);
        assert_eq!(dl.group_by, GroupColumn::FileType);
        assert!(!dl.group_ascending);
        assert!(!cfg.is_folder_view_locked(&downloads));

        // Unrelated folders remain at global defaults (Name asc, folders_first, Group None)
        let docs = cfg.get_folder_preferences(&documents);
        assert_eq!(docs.sort_by, SortBy::Name);
        assert!(docs.sort_ascending);
        assert!(docs.folder_on_top);
        assert!(!docs.files_first);
        assert_eq!(docs.group_by, GroupColumn::None);
    }

    #[test]
    fn test_sync_folder_preferences_uses_global_sort_and_group() {
        let mut cfg = AppConfig::default();
        cfg.view.sync_folder_preferences = true;

        let downloads = FilesPath::from(r"C:\Users\demo\Downloads");
        let documents = FilesPath::from(r"C:\Users\demo\Documents");

        cfg.update_folder_sort_and_group(
            &downloads,
            true,
            ViewMode::Details,
            0.25,
            SortBy::Size,
            false,
            true,
            false,
            GroupColumn::DateModified,
            true,
            false,
        );

        let docs = cfg.get_folder_preferences(&documents);
        assert_eq!(docs.sort_by, SortBy::Size);
        assert!(!docs.sort_ascending);
        assert_eq!(docs.group_by, GroupColumn::DateModified);
    }

    #[test]
    fn test_legacy_folder_preferences_json_defaults_to_view_locked() {
        let json = r#"{
            "view_mode": "grid",
            "zoom_level": 0.6,
            "sort_by": "datemodified",
            "sort_ascending": false,
            "folder_on_top": true,
            "group_by": "none"
        }"#;
        let prefs: FolderPreferences = serde_json::from_str(json).unwrap();
        assert!(prefs.view_locked);
        assert!(prefs.group_ascending);
        assert!(!prefs.files_first);
        assert_eq!(prefs.view_mode, ViewMode::Grid);
        assert_eq!(prefs.sort_by, SortBy::DateModified);
    }

    #[test]
    fn test_sidebar_and_render_backend_config_roundtrip() {
        let mut cfg = AppConfig::default();
        assert!(cfg.sidebar.sidebar_visible);
        assert!(!cfg.sidebar.sidebar_collapsed);
        assert_eq!(cfg.experimental.render_backend, "auto");
        assert!(!cfg.preferences.open_properties_in_separate_window);
        assert_eq!(cfg.view.sort_by, SortBy::Name);

        cfg.sidebar.sidebar_visible = false;
        cfg.sidebar.sidebar_collapsed = true;
        cfg.sidebar.expanded_paths = vec![r"C:\Users".to_string(), r"G:\My Drive".to_string()];
        cfg.sidebar.pinned_locations = vec![r"D:\Games".to_string(), r"D:\Projects".to_string()];
        cfg.sidebar.unpinned_explorer_locations = vec![r"c:\users\demo\music".to_string()];
        cfg.experimental.render_backend = "dgpu".to_string();
        cfg.preferences.open_properties_in_separate_window = true;

        let json = serde_json::to_string(&cfg).unwrap();
        let parsed: AppConfig = serde_json::from_str(&json).unwrap();
        assert!(!parsed.sidebar.sidebar_visible);
        assert!(parsed.sidebar.sidebar_collapsed);
        assert_eq!(parsed.sidebar.expanded_paths.len(), 2);
        assert_eq!(parsed.sidebar.pinned_locations, vec![r"D:\Games", r"D:\Projects"]);
        assert_eq!(parsed.sidebar.unpinned_explorer_locations, vec![r"c:\users\demo\music"]);
        assert_eq!(parsed.experimental.render_backend, "dgpu");
        assert!(parsed.preferences.open_properties_in_separate_window);
    }

    #[test]
    fn test_named_workspace_roundtrip_and_backward_compat() {
        let legacy_json = r#"{"open_tabs":[],"active_tab_index":0}"#;
        let legacy: SessionConfig = serde_json::from_str(legacy_json).unwrap();
        assert!(legacy.saved_workspaces.is_empty());

        let mut cfg = AppConfig::default();
        cfg.session.saved_workspaces.push(NamedWorkspace {
            name: "Dev".to_string(),
            tabs: vec![TabSession {
                path: r"X:\files-rs".to_string(),
                view_mode: ViewMode::Details,
                zoom_level: 1.0,
                secondary_pane_path: Some(r"C:\Users".to_string()),
            }],
            active_tab_index: 0,
            pane_layout: "horizontal".to_string(),
            active_pane: "primary".to_string(),
        });
        let json = serde_json::to_string(&cfg).unwrap();
        let parsed: AppConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.session.saved_workspaces.len(), 1);
        assert_eq!(parsed.session.saved_workspaces[0].name, "Dev");
        assert_eq!(parsed.session.saved_workspaces[0].tabs.len(), 1);
        assert_eq!(
            parsed.session.saved_workspaces[0].tabs[0].secondary_pane_path.as_deref(),
            Some(r"C:\Users")
        );
    }
}
