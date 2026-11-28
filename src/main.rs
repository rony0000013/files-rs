#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use files_rs::app::{AppState, AppWindow};
use files_rs::config::config::AppConfig;
use files_rs::config::settings_model::SettingsModel;
use files_rs::core::database::Database;
use files_rs::core::path_util::FilesPath;
use files_rs::ui::components::file_picker::{PickerConfig, PickerState};
use files_rs::ui::views::main_view::FileItems;
use gpui::AppContext as _;
use gpui::*;
use std::sync::{Arc, Mutex};

fn main() {
    let _logger = files_rs::core::logger::Logger::init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (positional_path, picker_config) = PickerConfig::from_args(&args);
    let picker_output_file = picker_config.as_ref().and_then(|c| c.output_file.clone());
    let is_picker_mode = picker_config.is_some();
    let picker_result: Arc<Mutex<Option<Vec<std::path::PathBuf>>>> = Arc::new(Mutex::new(None));

    let db_path = dirs::data_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("files-rs")
        .join("tags.db");
    if let Some(parent) = db_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let db = Arc::new(
        Database::new(db_path).unwrap_or_else(|_| {
            Database::new(std::path::PathBuf::from(":memory:"))
                .expect("Failed to initialize fallback in-memory database")
        }),
    );
    let progress = Arc::new(files_rs::core::progress::ProgressEngine::new());
    let default_root = dirs::home_dir().unwrap_or_else(|| {
        #[cfg(windows)]
        {
            std::path::PathBuf::from("C:\\")
        }
        #[cfg(not(windows))]
        {
            std::path::PathBuf::from("/")
        }
    });
    let root = if let Some(ref cfg) = picker_config {
        cfg.initial_dir
            .clone()
            .filter(|p| p.is_dir())
            .or_else(dirs::download_dir)
            .unwrap_or(default_root)
    } else if let Some(ref pos) = positional_path
        && pos.is_dir()
    {
        pos.clone()
    } else {
        default_root
    };

    let picker_config_app = picker_config;
    let picker_result_app = picker_result.clone();
    Application::new().run(move |cx| {
        let config = AppConfig::load();
        files_rs::ui::constants::ThemePalette::apply_from_appearance(&config.appearance);
        files_rs::ui::views::helpers::set_date_format_mode(&config.preferences.date_format);
        files_rs::ui::components::status_bar::set_size_unit_mode(&config.preferences.size_unit_format);
        if let Err(e) = files_rs::platform::windows::gpu_preference_service::apply_render_backend(
            &config.experimental.render_backend,
        ) {
            tracing::warn!("apply_render_backend failed: {:?}", e);
        }
        let initial_view_mode = if picker_config_app.is_some() {
            files_rs::config::config::ViewMode::Grid
        } else {
            config.view.last_view_mode
        };
        let mica_enabled = config.appearance.mica_enabled;
        let mica_alt = config.appearance.mica_alt;
        let transparent_window = config.appearance.transparent_window;
        let settings = cx.new(|_cx| SettingsModel::new(config));
        let nav = cx.new(|_cx| {
            files_rs::core::navigation_manager::NavigationState::new(
                FilesPath::new(&root),
                initial_view_mode,
            )
        });
        let loc = cx.new(|_cx| files_rs::localization::localization::LocalizationManager::new());
        let slot = cx.reserve_entity();
        let file_items = cx.insert_entity(slot, |_| FileItems::default());
        let mut state = AppState::new(
            FilesPath::new(&root),
            file_items,
            settings,
            loc,
            nav,
            progress.clone(),
            db.clone(),
            cx,
        );
        if let Some(cfg) = picker_config_app {
            state.picker = Some(PickerState::new(cfg));
            state.picker_result_out = Some(picker_result_app);
        }

        // gpui 0.2.2 only exposes Opaque/Transparent/Blurred (no native Mica
        // variants). Use Opaque (ACCENT_DISABLED: no legacy composition
        // policy): both Transparent (TRANSPARENTGRADIENT) and Blurred
        // (ACRYLICBLURBEHIND) install legacy accent policies that fight
        // window_vibrancy's DWMWA_SYSTEMBACKDROP_TYPE and composite opaque.
        // The actual Mica comes from apply_mica below; translucency comes
        // from the RGBA fills in the scene, not the window policy.
        let window_background = if transparent_window {
            WindowBackgroundAppearance::Transparent
        } else {
            WindowBackgroundAppearance::Opaque
        };

        let window_bounds = if is_picker_mode {
            Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(940.0), px(620.0)),
                cx,
            )))
        } else {
            Some(WindowBounds::Maximized(Bounds::new(
                point(px(0.0), px(0.0)),
                size(px(1280.0), px(800.0)),
            )))
        };

        let opts = WindowOptions {
            window_bounds,
            window_min_size: Some(size(px(500.0), px(340.0))),
            titlebar: None,
            window_background,
            ..Default::default()
        };

        cx.open_window(opts, move |window, cx| {
            #[cfg(windows)]
            {
                use raw_window_handle::{HasWindowHandle, RawWindowHandle};
                if let Ok(h) = window.window_handle()
                    && let RawWindowHandle::Win32(w) = h.as_raw() {
                        let hwnd_raw = w.hwnd.get();
                        files_rs::platform::windows::shell::apply_window_icon(hwnd_raw);
                        if mica_enabled {
                            files_rs::wallpaper_mica::set_main_hwnd(hwnd_raw);
                        }
                    }
                if mica_enabled {
                    let is_dark = files_rs::ui::constants::ThemePalette::current().is_dark;
                    if mica_alt {
                        if let Err(e) = window_vibrancy::apply_tabbed(&*window, Some(is_dark)) {
                            tracing::error!("apply_tabbed (MicaAlt) failed: {:?}", e);
                        } else {
                            tracing::info!("apply_tabbed (MicaAlt) applied");
                        }
                    } else if let Err(e) = window_vibrancy::apply_mica(&*window, Some(is_dark)) {
                        tracing::error!("apply_mica failed: {:?}", e);
                    } else {
                        tracing::info!("apply_mica applied");
                    }
                    // In-app Mica: last run's blurred wallpaper shows instantly;
                    // a background thread keeps it fresh on wallpaper change.
                    // Position tracking is free: the renderer slides the blur
                    // per-frame from the live window bounds (zero regen).
                    files_rs::wallpaper_mica::prime();
                    std::thread::spawn(files_rs::wallpaper_mica::ensure_async);
                    std::thread::spawn(files_rs::wallpaper_mica::watch_source);
                }
            }
            let rx = progress.subscribe();
            cx.new(|cx| AppWindow::new(state, rx, window, cx))
        })
        .expect("Failed to open window");
    });

    if is_picker_mode {
        let selected = picker_result.lock().ok().and_then(|g| g.clone());
        if let Some(paths) = selected {
            let joined: Vec<String> = paths
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect();
            let output_text = joined.join("\n");
            if !output_text.is_empty() {
                println!("{output_text}");
            }
            if let Some(out_path) = picker_output_file {
                let _ = std::fs::write(out_path, output_text);
            }
            std::process::exit(0);
        }
        std::process::exit(1);
    }
}
