use crate::config::config::AppConfig;
use gpui::*;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex, OnceLock,
};
use std::time::{Duration, Instant};

static SAVE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

pub struct SettingsModel {
    pub config: AppConfig,
    /// Last time settings were saved immediately (unused fallback)
    last_save: Option<Instant>,
    /// Monotonic generation for trailing-edge debounced background saves
    save_generation: Arc<AtomicU64>,
}

/// Trailing debounce interval so rapid edits never get dropped or hammer disk
const SAVE_DEBOUNCE_MS: u64 = 250;

impl SettingsModel {
    pub fn new(config: AppConfig) -> Self {
        Self {
            config,
            last_save: None,
            save_generation: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn config(&self) -> &AppConfig {
        &self.config
    }

    fn normalize_pin_key(s: &str) -> String {
        let trimmed = s.trim().trim_end_matches(['\\', '/']);
        #[cfg(windows)]
        {
            trimmed.replace('/', "\\").to_ascii_lowercase()
        }
        #[cfg(not(windows))]
        {
            trimmed.to_ascii_lowercase()
        }
    }

    pub fn pin_folder(
        &mut self,
        path: &crate::core::path_util::FilesPath,
        cx: &mut App,
        entity_id: EntityId,
    ) {
        self.update(
            |config| {
                let path_str = path.to_string_lossy().into_owned();
                let key = Self::normalize_pin_key(&path_str);
                config
                    .sidebar
                    .unpinned_explorer_locations
                    .retain(|p| Self::normalize_pin_key(p) != key);
                if !config
                    .sidebar
                    .pinned_locations
                    .iter()
                    .any(|p| Self::normalize_pin_key(p) == key)
                {
                    config.sidebar.pinned_locations.push(path_str);
                }
            },
            cx,
            entity_id,
        );
    }

    pub fn unpin_folder(
        &mut self,
        path: &crate::core::path_util::FilesPath,
        cx: &mut App,
        entity_id: EntityId,
    ) {
        self.update(
            |config| {
                let path_str = path.to_string_lossy().into_owned();
                let key = Self::normalize_pin_key(&path_str);
                config
                    .sidebar
                    .pinned_locations
                    .retain(|p| Self::normalize_pin_key(p) != key);
                if !key.is_empty()
                    && !config
                        .sidebar
                        .unpinned_explorer_locations
                        .iter()
                        .any(|p| Self::normalize_pin_key(p) == key)
                {
                    config.sidebar.unpinned_explorer_locations.push(key);
                }
            },
            cx,
            entity_id,
        );
    }

    pub fn set_pinned_locations(
        &mut self,
        locations: Vec<String>,
        cx: &mut App,
        entity_id: EntityId,
    ) {
        self.update(
            |config| {
                config.sidebar.pinned_locations = locations;
            },
            cx,
            entity_id,
        );
    }

    pub fn toggle_hidden_files(&mut self, cx: &mut App, entity_id: EntityId) {
        self.update(
            |config| {
                config.preferences.show_hidden_files = !config.preferences.show_hidden_files;
            },
            cx,
            entity_id,
        );
    }

    pub fn set_font_family(&mut self, family: String, cx: &mut App, entity_id: EntityId) {
        self.update(
            |config| {
                config.appearance.font_family = family;
            },
            cx,
            entity_id,
        );
    }

    pub fn set_font_size(&mut self, size: f64, cx: &mut App, entity_id: EntityId) {
        self.update(
            |config| {
                config.appearance.font_size = size;
            },
            cx,
            entity_id,
        );
    }

    pub fn toggle_mica_alt(&mut self, cx: &mut App, entity_id: EntityId) {
        self.update(
            |config| {
                config.appearance.mica_alt = !config.appearance.mica_alt;
            },
            cx,
            entity_id,
        );
    }

    pub fn toggle_dot_files(&mut self, cx: &mut App, entity_id: EntityId) {
        self.update(
            |config| {
                config.preferences.show_dot_files = !config.preferences.show_dot_files;
            },
            cx,
            entity_id,
        );
    }

    pub fn toggle_file_extensions(&mut self, cx: &mut App, entity_id: EntityId) {
        self.update(
            |config| {
                config.preferences.show_file_extensions = !config.preferences.show_file_extensions;
            },
            cx,
            entity_id,
        );
    }

    pub fn show_hidden_files(&self) -> bool {
        self.config.preferences.show_hidden_files
    }

    pub fn show_dot_files(&self) -> bool {
        self.config.preferences.show_dot_files
    }

    pub fn show_file_extensions(&self) -> bool {
        self.config.preferences.show_file_extensions
    }

    pub fn show_system_files(&self) -> bool {
        self.config.preferences.show_system_files
    }

    pub fn update<F>(&mut self, f: F, cx: &mut App, entity_id: EntityId)
    where
        F: FnOnce(&mut AppConfig),
    {
        f(&mut self.config);
        let generation = self
            .save_generation
            .fetch_add(1, Ordering::AcqRel)
            .wrapping_add(1);
        let gen_ref = Arc::clone(&self.save_generation);
        let snapshot = self.config.clone();
        self.last_save = Some(Instant::now());
        let executor = cx.background_executor().clone();
        cx.background_executor()
            .spawn(async move {
                executor.timer(Duration::from_millis(SAVE_DEBOUNCE_MS)).await;
                if gen_ref.load(Ordering::Acquire) != generation {
                    return;
                }
                let guard = SAVE_LOCK
                    .get_or_init(|| Mutex::new(()))
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                if gen_ref.load(Ordering::Acquire) == generation
                    && let Err(e) = snapshot.save() {
                        tracing::error!("Failed to save settings: {:?}", e);
                    }
                drop(guard);
            })
            .detach();
        cx.notify(entity_id);
    }
}

impl gpui::Render for SettingsModel {
    fn render(
        &mut self,
        _window: &mut gpui::Window,
        _cx: &mut gpui::Context<Self>,
    ) -> impl IntoElement {
        div().child("Settings Model (Internal)")
    }
}
