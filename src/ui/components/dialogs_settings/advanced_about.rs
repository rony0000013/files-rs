use super::*;

impl crate::ui::components::dialogs::DialogsView {
    pub(super) fn format_cache_bytes(bytes: u64) -> String {
        const KB: f64 = 1024.0;
        const MB: f64 = 1024.0 * 1024.0;
        const GB: f64 = 1024.0 * 1024.0 * 1024.0;
        let b = bytes as f64;
        if b >= GB {
            format!("{:.2} GB", b / GB)
        } else if b >= MB {
            format!("{:.0} MB", b / MB)
        } else if b >= KB {
            format!("{:.0} KB", b / KB)
        } else {
            format!("{} B", bytes)
        }
    }

    pub(super) fn format_count_commas(n: u32) -> String {
        let s = n.to_string();
        let mut out = String::with_capacity(s.len() + 2);
        for (i, ch) in s.chars().rev().enumerate() {
            if i > 0 && i % 3 == 0 {
                out.push(',');
            }
            out.push(ch);
        }
        out.chars().rev().collect()
    }

    pub(super) fn build_advanced_settings(
        config: &crate::config::config::AppConfig,
        data: &SettingsPreReadData,
        view: Entity<crate::app::AppWindow>,
    ) -> Div {
        let v_export = view.clone();
        let v_import = view.clone();
        let v_edit_json = view.clone();
        let v_clear_cache = view.clone();

        const MIN_LIMIT: f32 = 1024.0;
        const MAX_LIMIT: f32 = 32768.0;
        const STEP_LIMIT: f32 = 512.0;
        let current_limit = config.experimental.thumbnail_cache_size_limit.clamp(1024, 32768);
        let pct = ((current_limit as f32 - MIN_LIMIT) / (MAX_LIMIT - MIN_LIMIT)).clamp(0.0, 1.0);
        let track_w: f32 = 220.0;
        let thumb_d: f32 = 16.0;
        let thumb_left = (pct * (track_w - thumb_d)).clamp(0.0, track_w - thumb_d);
        let fill_w = (thumb_left + thumb_d * 0.5).clamp(4.0, track_w);

        // Estimate ~40 KB per 256px PNG on disk, 256 KB per GPU texture, plus <= 32 MB bitmap pool
        let est_disk_bytes = u64::from(current_limit) * 40 * 1024;
        let gpu_cap = crate::ui::components::bounded_image_cache::gpu_cache_capacity_for_limit(
            current_limit,
        );
        let est_vram_bytes = (gpu_cap as u64) * 256 * 1024;
        let est_ram_index_bytes = u64::from(current_limit) * 256;
        let est_total_mem_bytes = est_ram_index_bytes + 32 * 1024 * 1024;
        let actual_disk_text = if data.disk_thumb_count > 0 || data.disk_thumb_bytes > 0 {
            format!(
                "Actual on disk: {} files ({})",
                Self::format_count_commas(data.disk_thumb_count as u32),
                Self::format_cache_bytes(data.disk_thumb_bytes),
            )
        } else {
            format!("In-memory index: {} entries", data.cached_icon_count)
        };

        let track_bounds_for_canvas = data.ui_state.thumb_slider_track_bounds.clone();
        let track_bounds_for_down = data.ui_state.thumb_slider_track_bounds.clone();
        let v_slider = view.clone();

        let cache_items: Vec<AnyElement> = vec![
            Self::settings_expander_row(
                "Thumbnail cache capacity",
                Some(&format!(
                    "{} thumbnails • Est. disk: ~{} • GPU pool: {} textures (~{}) • RAM cap: ~{}",
                    Self::format_count_commas(current_limit),
                    Self::format_cache_bytes(est_disk_bytes),
                    gpu_cap,
                    Self::format_cache_bytes(est_vram_bytes),
                    Self::format_cache_bytes(est_total_mem_bytes),
                )),
                div()
                    .flex()
                    .flex_col()
                    .items_end()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight(600.0))
                                    .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                                    .child(format!(
                                        "{} (~{})",
                                        Self::format_count_commas(current_limit),
                                        Self::format_cache_bytes(est_disk_bytes),
                                    )),
                            )
                            .child(
                                div()
                                    .relative()
                                    .w(px(track_w))
                                    .h(px(22.0))
                                    .flex()
                                    .items_center()
                                    .cursor_pointer()
                                    .on_mouse_down(MouseButton::Left, move |event, _win, cx| {
                                        let click_x: f32 = event.position.x.into();
                                        let (left, width) = track_bounds_for_down
                                            .lock()
                                            .map(|g| *g)
                                            .unwrap_or((0.0, track_w));
                                        let w = if width > 1.0 { width } else { track_w };
                                        let ratio = ((click_x - left) / w).clamp(0.0, 1.0);
                                        let raw = MIN_LIMIT + ratio * (MAX_LIMIT - MIN_LIMIT);
                                        let snapped = ((raw / STEP_LIMIT).round() * STEP_LIMIT)
                                            .clamp(MIN_LIMIT, MAX_LIMIT) as u32;
                                        v_slider.update(cx, |this, cx| {
                                            this.state.settings_ui.thumb_slider_dragging = true;
                                            this.preview_thumbnail_cache_limit(snapped, cx);
                                        });
                                    })
                                    .child(
                                        gpui::canvas(
                                            move |bounds, _, _| {
                                                if let Ok(mut g) = track_bounds_for_canvas.lock() {
                                                    *g = (
                                                        f32::from(bounds.origin.x),
                                                        f32::from(bounds.size.width),
                                                    );
                                                }
                                            },
                                            |_, _, _, _| {},
                                        )
                                        .absolute()
                                        .inset_0(),
                                    )
                                    .child(
                                        div()
                                            .w(px(track_w))
                                            .h(px(4.0))
                                            .rounded(px(2.0))
                                            .bg(rgba(0xFFFFFF28u32)),
                                    )
                                    .child(
                                        div()
                                            .absolute()
                                            .left(px(0.0))
                                            .w(px(fill_w))
                                            .h(px(4.0))
                                            .rounded(px(2.0))
                                            .bg(rgb(0x4CC2FF)),
                                    )
                                    .child(
                                        div()
                                            .absolute()
                                            .left(px(thumb_left))
                                            .w(px(thumb_d))
                                            .h(px(thumb_d))
                                            .rounded(px(thumb_d * 0.5))
                                            .bg(rgb(0x4CC2FF))
                                            .border_2()
                                            .border_color(rgb(0xFFFFFF)),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(4.0))
                            .children([2048u32, 8192, 16384, 32768].into_iter().map(|limit| {
                                let v = view.clone();
                                let is_sel = config.experimental.thumbnail_cache_size_limit == limit;
                                let label = format!("{}k", limit / 1024);
                                Self::build_compact_btn(label, is_sel, move |_, _, cx| {
                                    v.update(cx, move |this, cx| {
                                        this.apply_thumbnail_cache_limit(limit, cx);
                                    });
                                })
                            })),
                    ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Clear cached thumbnails",
                Some(&format!(
                    "{} • RAM icon LRU: {} / {}",
                    actual_disk_text,
                    data.cached_icon_count,
                    current_limit
                )),
                Self::build_compact_btn("Clear Cache", false, move |_, _, cx| {
                    v_clear_cache.update(cx, |this, cx| {
                        this.clear_thumbnail_cache(cx);
                    });
                }),
            )
            .into_any_element(),
        ];

        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(Self::settings_clickable_card(
                Some("\u{EDE1}"),
                "Export settings",
                Some("Save a JSON backup of your settings, tags, and custom key/mouse bindings"),
                "\u{E8A7}",
                move |_, _, cx| {
                    v_export.update(cx, |this, cx| {
                        this.export_settings_backup(cx);
                    });
                },
            ))
            .child(Self::settings_clickable_card(
                Some("\u{EDE2}"),
                "Import settings",
                Some("Restore settings and custom bindings from your exported backup file"),
                "\u{E8A7}",
                move |_, _, cx| {
                    v_import.update(cx, |this, cx| {
                        this.import_settings_backup(cx);
                    });
                },
            ))
            .child(Self::settings_clickable_card(
                Some("\u{E8DA}"),
                "Edit settings file (settings.json)",
                Some(&format!(
                    "Open {}",
                    crate::config::config::AppConfig::config_path().display()
                )),
                "\u{E8A7}",
                move |_, _, cx| {
                    v_edit_json.update(cx, |this, cx| {
                        this.open_settings_json_file(cx);
                    });
                },
            ))
            .child(Self::settings_card(
                Some("\u{E7E8}"),
                "Open Files on Windows startup",
                Some("Automatically launch Files-Rust when signing into Windows"),
                Self::settings_toggle_switch(
                    config.experimental.open_on_windows_startup,
                    "open_on_windows_startup",
                    view.clone(),
                ),
            ))
            .child(Self::settings_card(
                Some("\u{E8E6}"),
                "Leave app running in background when window is closed",
                Some("Keep Files-Rust pre-warmed in the background for instant <10ms window launch"),
                Self::settings_toggle_switch(
                    config.experimental.leave_app_running_in_background,
                    "leave_app_running_in_background",
                    view.clone(),
                ),
            ))
            .child(Self::settings_card(
                Some("\u{E73E}"),
                "Verify copied files (CRC32)",
                Some("Re-read destination files after copying to verify byte integrity"),
                Self::settings_toggle_switch(
                    config.experimental.verify_copied_files,
                    "verify_copied_files",
                    view.clone(),
                ),
            ))
            .child(Self::settings_card(
                Some("\u{E75B}"),
                "Show system tray icon",
                Some("Display a quick-access icon in the notification area"),
                Self::settings_toggle_switch(
                    config.experimental.show_system_tray_icon,
                    "show_system_tray_icon",
                    view.clone(),
                ),
            ))
            .child(Self::settings_section_heading("Experimental feature flags"))
            .child(Self::settings_card(
                Some("\u{EC50}"),
                "Set Files as default file manager",
                Some("Intercept Explorer folder launches and open them in Files-Rust"),
                Self::settings_toggle_switch(
                    config.experimental.set_as_default_file_manager,
                    "set_as_default_file_manager",
                    view.clone(),
                ),
            ))
            .child(Self::settings_card(
                Some("\u{E8E5}"),
                "Replace Open / Save file dialog",
                Some("Use Files-Rust when applications open the system file picker"),
                Self::settings_toggle_switch(
                    config.experimental.replace_open_file_dialog,
                    "replace_open_file_dialog",
                    view.clone(),
                ),
            ))
            .child(Self::settings_expander(
                "advanced_cache",
                data.ui_state.is_expanded("advanced_cache"),
                "\u{EDA2}",
                "Cache thumbnails",
                Some("Persist extracted shell thumbnails for zero-latency directory reloads"),
                Some(
                    Self::settings_toggle_switch(
                        config.experimental.enable_thumbnail_cache,
                        "enable_thumbnail_cache",
                        view.clone(),
                    )
                    .into_any_element(),
                ),
                cache_items,
                view.clone(),
            ))
            .child(Self::settings_card(
                Some("\u{E8B7}"),
                "Show flatten folder options",
                Some("Enable flattening nested subfolders into the current directory from the context menu"),
                Self::settings_toggle_switch(
                    config.experimental.show_flatten_options,
                    "show_flatten_options",
                    view.clone(),
                ),
            ))
            .child({
                let ffmpeg_status = crate::core::optional_components::detect_ffmpeg_status();
                let is_installed = ffmpeg_status.is_installed();
                let is_managed = ffmpeg_status.is_managed();
                let badge = ffmpeg_status.badge_label();
                let v_ff = view.clone();
                let action_btn = if is_managed {
                    div()
                        .id("settings-uninstall-ffmpeg")
                        .px(px(12.0))
                        .py(px(5.0))
                        .rounded(px(5.0))
                        .bg(rgba(0xFFFFFF12u32))
                        .border(px(1.0))
                        .border_color(rgba(UiConstants::CARD_STROKE_RGBA))
                        .cursor_pointer()
                        .text_size(px(12.0))
                        .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.stop_propagation();
                            v_ff.update(cx, |this, cx| this.uninstall_optional_ffmpeg(cx));
                        })
                        .child("Uninstall")
                        .into_any_element()
                } else if is_installed {
                    div()
                        .px(px(10.0))
                        .py(px(4.0))
                        .rounded(px(5.0))
                        .bg(rgba(0x107C1033u32))
                        .text_size(px(11.5))
                        .text_color(rgb(0x6CCB5F))
                        .child("System Ready")
                        .into_any_element()
                } else {
                    div()
                        .id("settings-install-ffmpeg")
                        .px(px(12.0))
                        .py(px(5.0))
                        .rounded(px(5.0))
                        .bg(rgba(UiConstants::ACCENT_RGBA))
                        .cursor_pointer()
                        .text_size(px(12.0))
                        .font_weight(FontWeight(600.0))
                        .text_color(rgb(0xFFFFFF))
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.stop_propagation();
                            v_ff.update(cx, |this, cx| this.install_optional_ffmpeg(cx));
                        })
                        .child("Download & Install")
                        .into_any_element()
                };
                Self::settings_card(
                    Some("\u{E714}"),
                    "FFmpeg Video Engine (Optional)",
                    Some(&format!(
                        "Status: {badge} • Enables fast keyframe video scrubbing, thumbnails, and media conversion tools"
                    )),
                    action_btn,
                )
            })
            .child({
                let pdfium_status = crate::core::optional_components::detect_pdfium_status();
                let is_installed = pdfium_status.is_installed();
                let is_managed = pdfium_status.is_managed();
                let badge = pdfium_status.badge_label();
                let v_pdf = view.clone();
                let action_btn = if is_managed {
                    div()
                        .id("settings-uninstall-pdfium")
                        .px(px(12.0))
                        .py(px(5.0))
                        .rounded(px(5.0))
                        .bg(rgba(0xFFFFFF12u32))
                        .border(px(1.0))
                        .border_color(rgba(UiConstants::CARD_STROKE_RGBA))
                        .cursor_pointer()
                        .text_size(px(12.0))
                        .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.stop_propagation();
                            v_pdf.update(cx, |this, cx| this.uninstall_optional_pdfium(cx));
                        })
                        .child("Uninstall")
                        .into_any_element()
                } else if is_installed {
                    div()
                        .px(px(10.0))
                        .py(px(4.0))
                        .rounded(px(5.0))
                        .bg(rgba(0x107C1033u32))
                        .text_size(px(11.5))
                        .text_color(rgb(0x6CCB5F))
                        .child("System Ready")
                        .into_any_element()
                } else {
                    div()
                        .id("settings-install-pdfium")
                        .px(px(12.0))
                        .py(px(5.0))
                        .rounded(px(5.0))
                        .bg(rgba(UiConstants::ACCENT_RGBA))
                        .cursor_pointer()
                        .text_size(px(12.0))
                        .font_weight(FontWeight(600.0))
                        .text_color(rgb(0xFFFFFF))
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.stop_propagation();
                            v_pdf.update(cx, |this, cx| this.install_optional_pdfium(cx));
                        })
                        .child("Download & Install")
                        .into_any_element()
                };
                Self::settings_card(
                    Some("\u{EA90}"),
                    "PDFium High-Fidelity PDF Engine (Optional)",
                    Some(&format!(
                        "Status: {badge} • Chrome-grade CJK/form PDF rendering alongside built-in pure-Rust pdf-render"
                    )),
                    action_btn,
                )
            })
            .child({
                let rec = crate::core::model_registry::recommend_tier(
                    &crate::core::model_registry::detect_hardware_profile(),
                );
                let desc = format!(
                    "Auto-detected: {} • {} + {} + {} ({}-d {:?}, {} B/vec) • Disabled by default for <80 MB idle RAM",
                    rec.tier.label(),
                    rec.embedder_id,
                    rec.face_detector_id,
                    rec.face_embedder_id,
                    rec.mrl_dims,
                    rec.vector_dtype,
                    rec.bytes_per_vector,
                );
                let v_add = view.clone();
                let v_index = view.clone();
                let v_probe = view.clone();
                let v_models = view.clone();
                let models_dir = files_core::portable::resolve_data_dir(
                    dirs::data_dir()
                        .unwrap_or_else(|| std::path::PathBuf::from("."))
                        .join("files-rs"),
                )
                .join("models");
                let models_dir_nav = models_dir.clone();
                let storage_mode_desc = if files_core::portable::is_portable_mode() {
                    "Portable (portable.flag detected — config, DBs, and models stored beside executable)"
                } else {
                    "Standard (User Profile — create portable.flag beside executable for portable mode)"
                };
                let mut semantic_items: Vec<AnyElement> = vec![
                    Self::settings_expander_row(
                        "Storage mode",
                        Some(storage_mode_desc),
                        div()
                            .text_size(px(12.0))
                            .text_color(rgb(UiConstants::TEXT_SECONDARY_RGB))
                            .child(if files_core::portable::is_portable_mode() {
                                "Portable"
                            } else {
                                "Standard"
                            }),
                    )
                    .into_any_element(),
                    Self::settings_expander_row(
                        "Local AI models folder",
                        Some(&format!(
                            "Recommended tier: {} • {}",
                            rec.tier.label(),
                            models_dir.display()
                        )),
                        Self::build_compact_btn(
                            "Open Models Folder",
                            false,
                            move |_, _, cx| {
                                let p = models_dir_nav.clone();
                                let _ = std::fs::create_dir_all(&p);
                                v_models.update(cx, |this, cx| {
                                    this.navigate(crate::core::path_util::FilesPath::new(p), cx);
                                    this.close_dialog(cx);
                                });
                            },
                        ),
                    )
                    .into_any_element(),
                    Self::settings_expander_row(
                        "IMDb X-Ray character timelines",
                        Some("Match recurring faces across scene keyframes on allowlisted folders"),
                        Self::settings_toggle_switch(
                            config.search_indexing.xray_enabled,
                            "xray_enabled",
                            view.clone(),
                        ),
                    )
                    .into_any_element(),
                    Self::settings_expander_row(
                        "Indexed folder allowlist",
                        Some(&format!(
                            "{} folder(s) opted in • Tier 1 FTS5 metadata & subtitle indexing",
                            config.search_indexing.allowlist_folders.len()
                        )),
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(6.0))
                            .child(Self::build_compact_btn(
                                "+ Add Current Folder",
                                false,
                                move |_, _, cx| {
                                    v_add.update(cx, |this, cx| {
                                        this.add_semantic_index_current_folder(cx);
                                    });
                                },
                            ))
                            .child(Self::build_compact_btn(
                                "Index Now",
                                config.search_indexing.enabled
                                    && !config.search_indexing.allowlist_folders.is_empty(),
                                move |_, _, cx| {
                                    v_index.update(cx, |this, cx| {
                                        this.run_semantic_tier1_index_now(cx);
                                    });
                                },
                            ))
                            .child(Self::build_compact_btn(
                                "Check Runtimes",
                                false,
                                move |_, _, cx| {
                                    v_probe.update(cx, |this, cx| {
                                        this.probe_semantic_runtimes(cx);
                                    });
                                },
                            )),
                    )
                    .into_any_element(),
                ];
                for folder in &config.search_indexing.allowlist_folders {
                    let f_remove = folder.clone();
                    let v_rem = view.clone();
                    semantic_items.push(
                        Self::settings_expander_row(
                            folder,
                            Some("Included in semantic.db Tier 1 indexing"),
                            Self::build_compact_btn("Remove", false, move |_, _, cx| {
                                let target = f_remove.clone();
                                v_rem.update(cx, |this, cx| {
                                    this.remove_semantic_index_folder(target, cx);
                                });
                            }),
                        )
                        .into_any_element(),
                    );
                }
                Self::settings_expander(
                    "advanced_semantic_xray",
                    data.ui_state.is_expanded("advanced_semantic_xray"),
                    "\u{E721}",
                    "Semantic Search & IMDb X-Ray (Opt-In)",
                    Some(&desc),
                    Some(
                        Self::settings_toggle_switch(
                            config.search_indexing.enabled,
                            "search_indexing_enabled",
                            view.clone(),
                        )
                        .into_any_element(),
                    ),
                    semantic_items,
                    view.clone(),
                )
            })
            .child({
                let modes = [
                    ("both", "Both"),
                    ("radial", "Radial Dial"),
                    ("context", "Context Menu"),
                ];
                let mut pills = div().flex().flex_row().items_center().gap(px(4.0)).flex_wrap();
                for (code, label) in modes {
                    let v = view.clone();
                    let c_str = code.to_string();
                    let is_sel = config.experimental.file_tools_trigger_mode == code;
                    pills = pills.child(Self::build_compact_btn(
                        label,
                        is_sel,
                        move |_, _, cx| {
                            v.update(cx, |this, cx| {
                                this.set_string_setting("file_tools_trigger_mode", c_str.clone(), cx);
                            });
                        },
                    ));
                }
                Self::settings_card(
                    Some("\u{E90F}"),
                    "File Tools & Converter Trigger",
                    Some("Choose how Filee-style local convert/resize/PDF/archive tools open (Ctrl+Drag or Ctrl+Shift+T for Radial Dial)"),
                    pills,
                )
            })
            .child(Self::settings_section_heading("Graphics & Rendering"))
            .child({
                let backends = [
                    ("auto", "Auto"),
                    ("cpu", "CPU (Software)"),
                    ("igpu", "iGPU (Power Saving)"),
                    ("dgpu", "Dedicated GPU"),
                ];
                let mut backend_pills = div().flex().flex_row().items_center().gap(px(4.0)).flex_wrap();
                for (code, label) in backends {
                    let v = view.clone();
                    let c_str = code.to_string();
                    let is_sel = config.experimental.render_backend == code;
                    backend_pills = backend_pills.child(Self::build_compact_btn(
                        label,
                        is_sel,
                        move |_, _, cx| {
                            v.update(cx, |this, cx| {
                                this.set_string_setting("render_backend", c_str.clone(), cx);
                            });
                        },
                    ));
                }
                backend_pills = backend_pills.child(Self::build_compact_btn(
                    "Restart App",
                    false,
                    move |_, _, cx| {
                        if let Ok(exe) = std::env::current_exe() {
                            let _ = std::process::Command::new(exe).spawn();
                            cx.quit();
                        }
                    },
                ));
                static GPU_SUMMARY_CACHE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
                let gpu_summary = GPU_SUMMARY_CACHE.get_or_init(|| {
                    crate::platform::gpu_preference_service::detected_gpu_summary()
                });
                let gpu_desc = format!(
                    "Select preferred GPU/CPU adapter (restart required). Detected: {}",
                    gpu_summary
                );
                Self::settings_card(
                    Some("\u{E7F4}"),
                    "Render backend",
                    Some(&gpu_desc),
                    backend_pills,
                )
            })
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 10. ABOUT PAGE (Files-community AboutPage.xaml parity)
    // ─────────────────────────────────────────────────────────────────────────

    pub(super) fn build_about_settings(
        _config: &crate::config::config::AppConfig,
        data: &SettingsPreReadData,
        view: Entity<crate::app::AppWindow>,
    ) -> Div {
        let v_copy_ver = view.clone();
        let v_docs = view.clone();
        let v_repo = view.clone();
        let v_logs = view.clone();

        let oss_crates = [
            ("gpui (zed 0f009536)", "Apache-2.0"),
            ("gpui_platform / gpui_windows", "Apache-2.0"),
            ("tokio 1.54", "MIT"),
            ("windows-rs 0.62", "MIT / Apache-2.0"),
            ("git2 0.21", "MIT / Apache-2.0"),
            ("rusqlite 0.43", "MIT"),
            ("jwalk 0.9", "MIT"),
            ("nucleo 0.5", "MPL-2.0"),
            ("rayon 1.12", "MIT / Apache-2.0"),
            ("image 0.25", "MIT / Apache-2.0"),
            ("zip 9.9", "MIT"),
            ("lopdf 0.47", "MIT"),
        ];
        let mut crate_grid = div()
            .w_full()
            .p(px(16.0))
            .bg(rgba(0x00000018u32))
            .border_t(px(1.0))
            .border_color(rgba(UiConstants::CARD_STROKE_RGBA))
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(8.0));

        for (crate_name, license) in oss_crates {
            crate_grid = crate_grid.child(
                div()
                    .w(px(180.0))
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(4.0))
                    .bg(rgba(0xFFFFFF08u32))
                    .border(px(1.0))
                    .border_color(rgba(UiConstants::CARD_STROKE_RGBA))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight(600.0))
                            .text_color(rgb(0x60CDFF))
                            .child(crate_name),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                            .child(license),
                    ),
            );
        }

        let feedback_items: Vec<AnyElement> = vec![
            Self::settings_expander_row(
                "Submit feature request",
                Some("Share ideas for new features and workflows"),
                Self::build_compact_btn("Open GitHub Issues \u{E8A7}", false, {
                    let v = view.clone();
                    move |_, _, cx| {
                        v.update(cx, |this, cx| this.open_help(cx));
                    }
                }),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Submit bug report",
                Some("Report an issue or unexpected behavior"),
                Self::build_compact_btn("Report Bug \u{E8A7}", false, {
                    let v = view.clone();
                    move |_, _, cx| {
                        v.update(cx, |this, cx| this.open_help(cx));
                    }
                }),
            )
            .into_any_element(),
        ];

        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(Self::settings_card(
                Some("\u{E946}"),
                "Files-Rust (Files-community Unibody Edition)",
                Some("Version 0.1.0 • Rust 2024 Edition • GPUI (Zed 0f009536) Hardware-Accelerated Renderer"),
                Self::build_compact_btn("Copy Version Info", false, move |_, _, cx| {
                    v_copy_ver.update(cx, |this, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                            "Files-Rust v0.1.0 (GPUI Zed 0f009536, Rust 2024, Files-community Unibody Architecture)".to_string(),
                        ));
                        this.state.status_center.push_notification(
                            "Version info copied",
                            "Files-Rust v0.1.0 copied to clipboard".to_string(),
                            crate::ui::components::status_center::NotificationSeverity::Info,
                            None,
                        );
                        cx.notify();
                    });
                }),
            ))
            .child(Self::settings_clickable_card(
                Some("\u{EB51}"),
                "Sponsor Files Community on GitHub",
                Some("Support open-source development of the Files project"),
                "\u{E8A7}",
                {
                    let v = view.clone();
                    move |_, _, cx| {
                        v.update(cx, |this, cx| this.open_help(cx));
                    }
                },
            ))
            .child(Self::settings_section_heading("Help and support"))
            .child(Self::settings_clickable_card(
                Some("\u{E736}"),
                "Documentation",
                Some("Learn about keyboard shortcuts, AQS search syntax, and unibody features"),
                "\u{E8A7}",
                move |_, _, cx| {
                    v_docs.update(cx, |this, cx| this.open_help(cx));
                },
            ))
            .child(Self::settings_expander(
                "about_feedback",
                data.ui_state.is_expanded("about_feedback"),
                "\u{ED15}",
                "Feedback",
                Some("Submit feature requests or bug reports"),
                None,
                feedback_items,
                view.clone(),
            ))
            .child(Self::settings_clickable_card(
                Some("\u{E838}"),
                "Open config & log location",
                Some(&format!(
                    "{}",
                    crate::config::config::AppConfig::config_path()
                        .parent()
                        .unwrap_or_else(|| std::path::Path::new("."))
                        .display()
                )),
                "\u{E8A7}",
                move |_, _, cx| {
                    v_logs.update(cx, |this, cx| {
                        if let Some(parent) =
                            crate::config::config::AppConfig::config_path().parent()
                        {
                            this.navigate(
                                crate::core::path_util::FilesPath::from(parent.to_path_buf()),
                                cx,
                            );
                        }
                    });
                },
            ))
            .child(Self::settings_section_heading("Open source"))
            .child(Self::settings_expander(
                "about_oss",
                data.ui_state.is_expanded("about_oss"),
                "\u{E90F}",
                "Third-party libraries",
                Some("Open-source Rust crates powering Files-Rust"),
                None,
                vec![crate_grid.into_any_element()],
                view.clone(),
            ))
            .child(Self::settings_clickable_card(
                Some("\u{E774}"),
                "Open GitHub repository",
                Some("View source code and architecture specifications"),
                "\u{E8A7}",
                move |_, _, cx| {
                    v_repo.update(cx, |this, cx| this.open_help(cx));
                },
            ))
            .child({
                let v_logs = view.clone();
                Self::settings_clickable_card(
                    Some("\u{E838}"),
                    "Open log folder",
                    Some("Inspect application logs and diagnostics"),
                    "\u{E8A7}",
                    move |_, _, cx| {
                        v_logs.update(cx, |this, cx| this.open_log_file_location(cx));
                    },
                )
            })
            .child({
                let v_upd = view.clone();
                Self::settings_clickable_card(
                    Some("\u{E895}"),
                    "Check for updates",
                    Some(&format!("Current version: v{}", env!("CARGO_PKG_VERSION"))),
                    "\u{E72C}",
                    move |_, _, cx| {
                        v_upd.update(cx, |this, cx| this.check_for_updates(cx));
                    },
                )
            })
    }

}
