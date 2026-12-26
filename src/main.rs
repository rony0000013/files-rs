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
    let startup_t0 = std::time::Instant::now();
    let _logger = files_rs::core::logger::Logger::init();
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    let is_elevated_launch = raw_args.iter().any(|a| a == "--elevated-launch");
    let no_auto_elevate = raw_args.iter().any(|a| a == "--no-auto-elevate");
    let args: Vec<String> = raw_args
        .into_iter()
        .filter(|a| a != "--elevated-launch" && a != "--no-auto-elevate")
        .collect();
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
            .unwrap_or_else(|| default_root.clone())
    } else if let Some(ref pos) = positional_path
        && pos.is_dir()
    {
        pos.clone()
    } else {
        default_root.clone()
    };

    let config_early = AppConfig::load();
    #[cfg(windows)]
    {
        if files_rs::platform::shell::is_process_elevated() {
            files_rs::platform::shell::enable_backup_restore_privileges();
        } else if config_early.preferences.always_run_as_admin
            && !is_elevated_launch
            && !no_auto_elevate
            && !is_picker_mode
            && files_rs::platform::shell::relaunch_elevated(positional_path.as_deref()).is_ok()
        {
            return;
        }
    }
    files_rs::core::transfer::set_transfer_options(
        config_early.experimental.verify_copied_files,
        config_early.experimental.copy_speed_limit_mbps,
    );
    let keep_in_bg = config_early.experimental.leave_app_running_in_background;
    if !is_picker_mode
        && !is_elevated_launch
        && keep_in_bg
        && std::env::var_os("FILES_RS_MULTI_INSTANCE").is_none()
        && files_rs::core::ipc::try_forward_to_running_instance(positional_path.as_deref())
    {
        tracing::info!("Forwarded launch to running background instance");
        return;
    }

    let picker_config_app = picker_config;
    let picker_result_app = picker_result.clone();
    let default_root_for_ipc = default_root.clone();
    gpui_platform::application().run(move |cx| {
        let config = config_early;
        files_rs::ui::constants::ThemePalette::apply_from_appearance(&config.appearance);
        files_rs::ui::views::helpers::set_date_format_mode(&config.preferences.date_format);
        files_rs::ui::components::status_bar::set_size_unit_mode(&config.preferences.size_unit_format);
        let _crash_reporter = files_rs::core::crash_reporter::CrashReporter::init();
        #[cfg(windows)]
        {
            let backend_bg = config.experimental.render_backend.clone();
            std::thread::spawn(move || {
                if let Err(e) =
                    files_rs::platform::windows::gpu_preference_service::apply_render_backend(
                        &backend_bg,
                    )
                {
                    tracing::warn!("apply_render_backend failed: {:?}", e);
                }
            });
            files_rs::platform::windows::usn_journal::index_drive_background(
                std::path::PathBuf::from("C:\\"),
                false,
            );
        }
        let initial_view_mode = if picker_config_app.is_some() {
            files_rs::config::config::ViewMode::Grid
        } else {
            config.view.last_view_mode
        };
        let mica_enabled = config.appearance.mica_enabled;
        let mica_alt = config.appearance.mica_alt;
        let transparent_window = config.appearance.transparent_window;
        let backdrop_material = config.appearance.backdrop_material.clone();
        let initial_locale = config.preferences.locale.clone();
        let saved_win_size = config.window_size;
        let saved_win_maximized = config.window_maximized;
        let initial_root = if is_picker_mode || positional_path.is_some() {
            root.clone()
        } else {
            match config.session.startup_mode.as_str() {
                "specific_pages" => config
                    .session
                    .startup_pages
                    .first()
                    .filter(|p| !p.trim().is_empty())
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(|| root.clone()),
                "home" => std::path::PathBuf::from("Home"),
                _ => root.clone(),
            }
        };
        let settings = cx.new(|_cx| SettingsModel::new(config));
        let nav = cx.new(|_cx| {
            files_rs::core::navigation_manager::NavigationState::new(
                FilesPath::new(&initial_root),
                initial_view_mode,
            )
        });
        let loc = cx.new(|_cx| {
            let mut m = files_rs::localization::localization::LocalizationManager::new();
            if !initial_locale.is_empty() && initial_locale != "en" {
                m.set_language(&initial_locale);
            }
            m
        });
        let slot = cx.reserve_entity();
        let file_items = cx.insert_entity(slot, |_| FileItems::default());
        let mut state = AppState::new(
            FilesPath::new(&initial_root),
            file_items,
            settings.clone(),
            loc.clone(),
            nav,
            progress.clone(),
            db.clone(),
            cx,
        );
        if let Some(cfg) = picker_config_app {
            state.picker = Some(PickerState::new(cfg));
            state.picker_result_out = Some(picker_result_app);
        }

        let window_background = if transparent_window {
            WindowBackgroundAppearance::Transparent
        } else if mica_enabled && mica_alt {
            WindowBackgroundAppearance::MicaAltBackdrop
        } else if mica_enabled {
            WindowBackgroundAppearance::MicaBackdrop
        } else if backdrop_material.eq_ignore_ascii_case("acrylic") {
            WindowBackgroundAppearance::Blurred
        } else {
            WindowBackgroundAppearance::Opaque
        };

        let window_bounds = if is_picker_mode {
            Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(940.0), px(620.0)),
                cx,
            )))
        } else if let Some((w, h)) = saved_win_size.filter(|(w, h)| *w >= 500.0 && *h >= 340.0) {
            let bounds = Bounds::centered(None, size(px(w), px(h)), cx);
            if saved_win_maximized {
                Some(WindowBounds::Maximized(bounds))
            } else {
                Some(WindowBounds::Windowed(bounds))
            }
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

        let progress_main = progress.clone();
        let open_task = cx.open_window(opts, move |window, cx| {
            #[cfg(windows)]
            {
                use raw_window_handle::{HasWindowHandle, RawWindowHandle};
                if let Ok(h) = HasWindowHandle::window_handle(window)
                    && let RawWindowHandle::Win32(w) = h.as_raw() {
                        let hwnd_raw = w.hwnd.get();
                        files_rs::platform::windows::shell::apply_window_icon(hwnd_raw);
                        if mica_enabled {
                            files_rs::wallpaper_mica::set_main_hwnd(hwnd_raw);
                        }
                    }
                if mica_enabled {
                    // In-app Mica: last run's blurred wallpaper shows instantly;
                    // a background thread keeps it fresh on wallpaper change.
                    // Position tracking is free: the renderer slides the blur
                    // per-frame from the live window bounds (zero regen).
                    files_rs::wallpaper_mica::prime();
                    std::thread::spawn(files_rs::wallpaper_mica::ensure_async);
                    std::thread::spawn(files_rs::wallpaper_mica::watch_source);
                }
            }
            let rx = progress_main.subscribe();
            cx.new(|cx| AppWindow::new(state, rx, window, cx))
        });
        cx.spawn(async move |_| {
            if let Err(e) = open_task.await {
                panic!("Failed to open window: {:?}", e);
            }
        })
        .detach();
        tracing::info!(
            "Startup: window opened in {:.1}ms",
            startup_t0.elapsed().as_secs_f64() * 1000.0
        );

        if !is_picker_mode && keep_in_bg {
            let ipc_rx = files_rs::core::ipc::start_ipc_server();
            let settings_ipc = settings.clone();
            let loc_ipc = loc.clone();
            let progress_ipc = progress.clone();
            let db_ipc = db.clone();
            let default_root_ipc = default_root_for_ipc.clone();
            cx.spawn(async move |cx| {
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(100))
                        .await;
                    while let Ok(req_path) = ipc_rx.try_recv() {
                        let target_root = req_path
                            .filter(|p| p.is_dir())
                            .unwrap_or_else(|| default_root_ipc.clone());
                        cx.update(|cx| {
                            let cfg = settings_ipc.read(cx);
                            let view_mode = cfg.config.view.last_view_mode;
                            let mica_en = cfg.config.appearance.mica_enabled;
                            let mica_a = cfg.config.appearance.mica_alt;
                            let transp = cfg.config.appearance.transparent_window;
                            let mat = cfg.config.appearance.backdrop_material.clone();
                            let win_bg = if transp {
                                WindowBackgroundAppearance::Transparent
                            } else if mica_en && mica_a {
                                WindowBackgroundAppearance::MicaAltBackdrop
                            } else if mica_en {
                                WindowBackgroundAppearance::MicaBackdrop
                            } else if mat.eq_ignore_ascii_case("acrylic") {
                                WindowBackgroundAppearance::Blurred
                            } else {
                                WindowBackgroundAppearance::Opaque
                            };
                            let nav = cx.new(|_| {
                                files_rs::core::navigation_manager::NavigationState::new(
                                    FilesPath::new(&target_root),
                                    view_mode,
                                )
                            });
                            let slot = cx.reserve_entity();
                            let fi = cx.insert_entity(slot, |_| FileItems::default());
                            let st = AppState::new(
                                FilesPath::new(&target_root),
                                fi,
                                settings_ipc.clone(),
                                loc_ipc.clone(),
                                nav,
                                progress_ipc.clone(),
                                db_ipc.clone(),
                                cx,
                            );
                            let prog = progress_ipc.clone();
                            let opts = WindowOptions {
                                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                                    None,
                                    size(px(1280.0), px(800.0)),
                                    cx,
                                ))),
                                window_min_size: Some(size(px(500.0), px(340.0))),
                                titlebar: None,
                                window_background: win_bg,
                                ..Default::default()
                            };
                            let task = cx.open_window(opts, move |window, cx| {
                                let rx = prog.subscribe();
                                cx.new(|cx| AppWindow::new(st, rx, window, cx))
                            });
                            cx.spawn(async move |_| {
                                let _ = task.await;
                            })
                            .detach();
                        });
                    }
                }
            })
            .detach();
        }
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
