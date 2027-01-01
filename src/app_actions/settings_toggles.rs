use super::*;

impl AppWindow {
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

    /// Switch the keyboard interaction profile (`Standard`, `Vim`, or `Orthodox`).
    pub fn set_keybinding_profile(
        &mut self,
        profile: crate::config::config::KeybindingProfile,
        cx: &mut Context<Self>,
    ) {
        let settings = self.state.settings.clone();
        settings.update(cx, |s, _cx| {
            s.config.preferences.keybinding_profile = profile;
            let _ = s.config.save();
        });
        cx.notify();
    }

    /// Auto-fit Details view columns to the longest visible item name.
    pub fn auto_fit_columns(&mut self, cx: &mut Context<Self>) {
        let pane_focus = self.state.active_pane_focus();
        let view = self.state.pane_view_mut(pane_focus);
        let max_chars = view
            .items
            .iter()
            .take(500)
            .map(|it| it.name.chars().count())
            .max()
            .unwrap_or(24);
        let fitted = ((max_chars as f32) * 7.5 + 56.0).clamp(180.0, 520.0);
        view.column_widths.name = fitted;
        view.column_widths.date = 148.0;
        view.column_widths.type_col = 112.0;
        view.column_widths.size = 86.0;
        cx.notify();
    }

    /// Reset Details view column order back to default.
    pub fn reset_details_column_order(&mut self, cx: &mut Context<Self>) {
        let pane_focus = self.state.active_pane_focus();
        let view = self.state.pane_view_mut(pane_focus);
        view.column_order = crate::ui::views::types::default_column_order();
        view.column_visibility = crate::ui::views::types::ColumnVisibility::default();
        cx.notify();
    }

    /// Persist the current toolbar order & hidden buttons into `settings.json`.
    fn persist_toolbar_customization(&mut self, cx: &mut Context<Self>) {
        let order = self.state.main_view.toolbar_customization.button_order.clone();
        let hidden: Vec<String> = self
            .state
            .main_view
            .toolbar_customization
            .visible_buttons
            .iter()
            .filter_map(|(k, &v)| if !v { Some(k.clone()) } else { None })
            .collect();
        let settings = self.state.settings.clone();
        settings.update(cx, |s, _| {
            s.config.appearance.toolbar_button_order = order;
            s.config.appearance.toolbar_hidden_buttons = hidden;
            let _ = s.config.save();
        });
    }

    /// Toggle visibility of a toolbar button by ID.
    pub fn toggle_toolbar_button(&mut self, id: &str, cx: &mut Context<Self>) {
        self.state.main_view.toolbar_customization.toggle(id);
        self.persist_toolbar_customization(cx);
        cx.notify();
    }

    /// Reorder a toolbar button up (`delta = -1`) or down (`delta = 1`).
    pub fn move_toolbar_button(&mut self, id: &str, delta: isize, cx: &mut Context<Self>) {
        self.state
            .main_view
            .toolbar_customization
            .move_button(id, delta);
        self.persist_toolbar_customization(cx);
        cx.notify();
    }

    /// Reset toolbar button order and visibility to defaults.
    pub fn reset_toolbar_customization(&mut self, cx: &mut Context<Self>) {
        self.state.main_view.toolbar_customization.reset();
        self.persist_toolbar_customization(cx);
        cx.notify();
    }

    /// Export the active appearance palette as a declarative `theme.toml` file.
    pub fn export_current_theme_toml(&mut self, cx: &mut Context<Self>) {
        let palette = crate::ui::constants::ThemePalette::current();
        let preset_name = self.state.settings.read(cx).config().appearance.theme_preset.clone();
        let pack = files_core::theme_pack::ThemePack {
            name: if preset_name == "Default" || preset_name.is_empty() {
                "Custom Export".to_string()
            } else {
                preset_name.clone()
            },
            is_dark: palette.is_dark,
            accent_hex: format!("#{:06X}", palette.accent_rgb),
            bg_main_hex: format!("#{:06X}", palette.bg_main_rgb),
            bg_sidebar_hex: format!("#{:06X}", (palette.bg_sidebar_rgba >> 8) & 0xFFFFFF),
            bg_card_hex: format!("#{:06X}", (palette.bg_card_rgba >> 8) & 0xFFFFFF),
            text_primary_hex: format!("#{:06X}", palette.text_primary_rgb),
            text_secondary_hex: format!("#{:06X}", (palette.text_secondary_rgba >> 8) & 0xFFFFFF),
            border_hex: format!("#{:06X}", (palette.card_stroke_rgba >> 8) & 0xFFFFFF),
            corner_radius: 8.0,
            row_density: files_core::theme_pack::RowDensity::Standard,
        };
        let toml = files_core::theme_pack::export_theme_pack_toml(&pack);
        let slug: String = pack
            .name
            .to_ascii_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        let themes_dir = crate::config::config::AppConfig::config_path()
            .parent()
            .map(|p| p.join("themes"))
            .unwrap_or_else(|| std::path::PathBuf::from("themes"));
        if let Err(e) = std::fs::create_dir_all(&themes_dir) {
            self.push_toast(
                format!("Failed to create themes folder: {e}"),
                crate::ui::components::status_center::ToastSeverity::Error,
                cx,
            );
            return;
        }
        let target = themes_dir.join(format!("{slug}.toml"));
        match std::fs::write(&target, toml) {
            Ok(()) => self.push_toast(
                format!("Exported theme to {}", target.display()),
                crate::ui::components::status_center::ToastSeverity::Success,
                cx,
            ),
            Err(e) => self.push_toast(
                format!("Failed to export theme: {e}"),
                crate::ui::components::status_center::ToastSeverity::Error,
                cx,
            ),
        }
    }

    /// Append a starter custom shell hook (user can customize command/extensions in `settings.json`).
    pub fn add_sample_custom_hook(&mut self, cx: &mut Context<Self>) {
        let settings = self.state.settings.clone();
        settings.update(cx, |s, _| {
            s.config.preferences.custom_hooks.push(files_core::hooks::CustomHook {
                name: "Echo File Path".to_string(),
                command: "echo {path}".to_string(),
                extensions: Vec::new(),
                kind: files_core::hooks::HookKind::ContextAction,
                timeout_ms: 3_000,
            });
            let _ = s.config.save();
        });
        cx.notify();
    }

    /// Remove a custom shell hook by index.
    pub fn remove_custom_hook(&mut self, idx: usize, cx: &mut Context<Self>) {
        let settings = self.state.settings.clone();
        settings.update(cx, |s, _| {
            if idx < s.config.preferences.custom_hooks.len() {
                s.config.preferences.custom_hooks.remove(idx);
                let _ = s.config.save();
            }
        });
        cx.notify();
    }

    /// Reset theme & preset overrides back to the OS default (`SetDefaultTheme`).
    pub fn reset_theme_to_default(&mut self, cx: &mut Context<Self>) {
        let settings = self.state.settings.clone();
        settings.update(cx, |s, _| {
            s.config.appearance.theme = "system".to_string();
            s.config.appearance.theme_preset = "Default".to_string();
            s.config.appearance.custom_accent_hex = None;
            s.config.appearance.custom_surface_hex = None;
            s.config.appearance.custom_sidebar_hex = None;
            let _ = s.config.save();
            crate::ui::constants::ThemePalette::apply_from_appearance(&s.config.appearance);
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

    /// Relaunch the app with Windows UAC elevation, optionally opening at `target_path`.
    pub fn relaunch_as_admin_at(
        &mut self,
        target_path: Option<std::path::PathBuf>,
        cx: &mut Context<Self>,
    ) {
        match crate::platform::shell::relaunch_elevated(target_path.as_deref()) {
            Ok(()) => {
                self.push_toast(
                    "Opening elevated Administrator window…",
                    crate::ui::components::status_center::ToastSeverity::Info,
                    cx,
                );
            }
            Err(e) => {
                self.push_toast(
                    e,
                    crate::ui::components::status_center::ToastSeverity::Warning,
                    cx,
                );
            }
        }
    }

    /// Set and persist the default terminal application used by `Open in Terminal` and `Ctrl+``.
    pub fn set_terminal_app(
        &mut self,
        terminal: crate::core::terminal_service::TerminalType,
        cx: &mut Context<Self>,
    ) {
        self.state.settings.update(cx, |s, _| {
            s.config.terminal_app = terminal;
            let _ = s.config.save();
        });
        cx.notify();
    }

    /// Save the custom terminal executable path & arguments from `SettingsUiState`.
    pub fn apply_custom_terminal_settings(&mut self, cx: &mut Context<Self>) {
        let path = self.state.settings_ui.custom_terminal_path.text.clone();
        let args = self.state.settings_ui.custom_terminal_args.text.clone();
        self.set_terminal_app(
            crate::core::terminal_service::TerminalType::Custom { path, args },
            cx,
        );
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
                "always_run_as_admin" => {
                    s.config.preferences.always_run_as_admin =
                        !s.config.preferences.always_run_as_admin
                }
                "show_age_indicators" => {
                    s.config.preferences.show_age_indicators =
                        !s.config.preferences.show_age_indicators
                }
                "show_hover_preview" => {
                    s.config.preferences.show_hover_preview =
                        !s.config.preferences.show_hover_preview
                }
                "color_filter_extensions" => {
                    s.config.preferences.color_filter_extensions =
                        !s.config.preferences.color_filter_extensions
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
                "search_indexing_enabled" => {
                    s.config.search_indexing.enabled = !s.config.search_indexing.enabled;
                }
                "xray_enabled" => {
                    s.config.search_indexing.xray_enabled = !s.config.search_indexing.xray_enabled;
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
            show_age_indicators,
            show_hover_preview,
            color_filter_extensions,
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
                cfg.preferences.show_age_indicators,
                cfg.preferences.show_hover_preview,
                cfg.preferences.color_filter_extensions,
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
            view.show_age_indicators = show_age_indicators;
            view.show_hover_preview = show_hover_preview;
            view.color_filter_extensions = color_filter_extensions;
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
            let tray_manager = self.state.tray_manager.clone();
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
                        let mut svc = tray_manager.lock();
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
                let _ = weak.update(&mut async_cx, |this, cx| {
                    this.state.status_center.push_notification(
                        "Indexing folder sizes".to_string(),
                        format!(
                            "Scanning {} drive(s) in the background\u{2026}",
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
                        0,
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

    /// Download and install FFmpeg into the managed tools directory with Status Center progress.
    pub fn install_optional_ffmpeg(&mut self, cx: &mut Context<Self>) {
        let progress_engine = self.state.progress_engine.clone();
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        cx.foreground_executor()
            .spawn(async move {
                use crate::core::progress::OpKind;
                let job_id = progress_engine
                    .start_job("Installing FFmpeg (optional component)".to_string(), OpKind::Copy)
                    .await;
                let engine_cb = progress_engine.clone();
                let (tx, rx) = tokio::sync::oneshot::channel();
                std::thread::spawn(move || {
                    let rt = crate::core::transfer::io_handle();
                    let res = crate::core::optional_components::install_ffmpeg_blocking(
                        |pct, msg| {
                            let done = (pct.clamp(0.0, 1.0) * 100.0) as u64;
                            rt.block_on(engine_cb.report_with_items(
                                job_id, done, 100, done, 100, msg,
                            ));
                        },
                    );
                    let _ = tx.send(res);
                });
                let result = rx.await;
                match result {
                    Ok(Ok(_path)) => {
                        progress_engine.complete_job(job_id).await;
                        let _ = weak.update(&mut async_cx, |this, cx| {
                            this.state.status_center.push_notification(
                                "FFmpeg Installed".to_string(),
                                "Enhanced video scrubbing and media previews are now active.".to_string(),
                                crate::ui::components::status_center::ToastSeverity::Success,
                                None,
                            );
                            cx.notify();
                        });
                    }
                    Ok(Err(e)) => {
                        let msg = e.to_string();
                        progress_engine.fail_job(job_id, msg.clone()).await;
                        let _ = weak.update(&mut async_cx, |this, cx| {
                            this.state.status_center.push_notification(
                                "FFmpeg Install Failed".to_string(),
                                msg,
                                crate::ui::components::status_center::ToastSeverity::Warning,
                                None,
                            );
                            cx.notify();
                        });
                    }
                    Err(_) => {
                        progress_engine
                            .fail_job(job_id, "Installer worker exited unexpectedly".to_string())
                            .await;
                    }
                }
            })
            .detach();
    }

    /// Remove the managed FFmpeg installation.
    pub fn uninstall_optional_ffmpeg(&mut self, cx: &mut Context<Self>) {
        match crate::core::optional_components::uninstall_ffmpeg() {
            Ok(()) => {
                self.state.status_center.push_notification(
                    "FFmpeg Removed".to_string(),
                    "Removed managed FFmpeg binaries.".to_string(),
                    crate::ui::components::status_center::ToastSeverity::Info,
                    None,
                );
            }
            Err(e) => {
                self.state.status_center.push_notification(
                    "Uninstall Failed".to_string(),
                    e.to_string(),
                    crate::ui::components::status_center::ToastSeverity::Warning,
                    None,
                );
            }
        }
        cx.notify();
    }

    /// Download and install PDFium into the managed tools directory with Status Center progress.
    pub fn install_optional_pdfium(&mut self, cx: &mut Context<Self>) {
        let progress_engine = self.state.progress_engine.clone();
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        cx.foreground_executor()
            .spawn(async move {
                use crate::core::progress::OpKind;
                let job_id = progress_engine
                    .start_job("Installing PDFium (optional component)".to_string(), OpKind::Copy)
                    .await;
                let engine_cb = progress_engine.clone();
                let (tx, rx) = tokio::sync::oneshot::channel();
                std::thread::spawn(move || {
                    let rt = crate::core::transfer::io_handle();
                    let res = crate::core::optional_components::install_pdfium_blocking(
                        |pct, msg| {
                            let done = (pct.clamp(0.0, 1.0) * 100.0) as u64;
                            rt.block_on(engine_cb.report_with_items(
                                job_id, done, 100, done, 100, msg,
                            ));
                        },
                    );
                    let _ = tx.send(res);
                });
                let result = rx.await;
                match result {
                    Ok(Ok(_path)) => {
                        progress_engine.complete_job(job_id).await;
                        let _ = weak.update(&mut async_cx, |this, cx| {
                            this.state.status_center.push_notification(
                                "PDFium Installed".to_string(),
                                "High-fidelity PDFium engine is now ready.".to_string(),
                                crate::ui::components::status_center::ToastSeverity::Success,
                                None,
                            );
                            cx.notify();
                        });
                    }
                    Ok(Err(e)) => {
                        let msg = e.to_string();
                        progress_engine.fail_job(job_id, msg.clone()).await;
                        let _ = weak.update(&mut async_cx, |this, cx| {
                            this.state.status_center.push_notification(
                                "PDFium Install Failed".to_string(),
                                msg,
                                crate::ui::components::status_center::ToastSeverity::Warning,
                                None,
                            );
                            cx.notify();
                        });
                    }
                    Err(_) => {
                        progress_engine
                            .fail_job(job_id, "Installer worker exited unexpectedly".to_string())
                            .await;
                    }
                }
            })
            .detach();
    }

    /// Remove the managed PDFium installation.
    pub fn uninstall_optional_pdfium(&mut self, cx: &mut Context<Self>) {
        match crate::core::optional_components::uninstall_pdfium() {
            Ok(()) => {
                self.state.status_center.push_notification(
                    "PDFium Removed".to_string(),
                    "Reverted to built-in pure-Rust pdf-render engine.".to_string(),
                    crate::ui::components::status_center::ToastSeverity::Info,
                    None,
                );
            }
            Err(e) => {
                self.state.status_center.push_notification(
                    "Uninstall Failed".to_string(),
                    e.to_string(),
                    crate::ui::components::status_center::ToastSeverity::Warning,
                    None,
                );
            }
        }
        cx.notify();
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
    pub fn toggle_shortcut_overlay(&mut self, cx: &mut Context<Self>) {
        self.state.show_shortcut_overlay = !self.state.show_shortcut_overlay;
        cx.notify();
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
                "file_tools_trigger_mode" => {
                    crate::core::file_tools::set_trigger_mode(&value);
                    s.config.experimental.file_tools_trigger_mode = value;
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
            let mut idx = self.state.icon_dir_index.lock();
            crate::app_state::clear_icon_cache(&mut cache, &mut idx);
        }
        if let Ok(mut rc) = self.state.render_icon_cache.lock() {
            rc.clear();
        }
        self.state.main_view.icon_paths.clear();
        self.state.main_view.icon_render_images.clear();
        self.state.secondary_view.icon_paths.clear();
        self.state.secondary_view.icon_render_images.clear();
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
            crate::platform::ocr::recognize_image_text(&p)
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

    /// Check GitHub releases for application updates off-thread (`AppUpdateService`).
    pub fn check_for_updates(&mut self, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let current = env!("CARGO_PKG_VERSION").to_string();
        let bg = cx.background_executor().spawn(async move {
            let svc = crate::core::update_service::AppUpdateService::new(
                "files-rs/files-rs",
                &current,
            );
            match svc.check_latest() {
                Ok(Some(latest)) if svc.update_available(&latest) => Ok(format!(
                    "Update available: {} (current: v{})",
                    latest.version(),
                    current
                )),
                Ok(_) => Ok(format!("You are up to date (v{current})")),
                Err(e) => Err(e),
            }
        });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| match res {
                    Ok(msg) => this.push_toast(
                        msg,
                        crate::ui::components::status_center::ToastSeverity::Info,
                        cx,
                    ),
                    Err(e) => this.push_toast(
                        format!("Update check failed: {e}"),
                        crate::ui::components::status_center::ToastSeverity::Warning,
                        cx,
                    ),
                });
            })
            .detach();
    }

    /// Walk ancestors of the active pane's current directory to find a `.git` repository root
    /// and open it in VS Code (`code`) or fall back to the default terminal.
    pub fn open_repo_in_ide(&mut self, cx: &mut Context<Self>) {
        let start = self.state.active_view().primary_path.as_path().to_path_buf();
        let repo_root = start
            .ancestors()
            .find(|dir| dir.join(".git").exists())
            .map(|dir| dir.to_path_buf());

        let Some(root) = repo_root else {
            self.push_toast(
                "No Git repository found in this folder or its parents".to_string(),
                crate::ui::components::status_center::ToastSeverity::Info,
                cx,
            );
            return;
        };

        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let root_clone = root.clone();
        let bg = cx.background_executor().spawn(async move {
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                const CREATE_NO_WINDOW: u32 = 0x08000000;
                std::process::Command::new("cmd")
                    .args(["/C", "code"])
                    .arg(&root_clone)
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn()
                    .map(|_| ())
                    .map_err(|e| e.to_string())
            }
            #[cfg(not(windows))]
            {
                std::process::Command::new("code")
                    .arg(&root_clone)
                    .spawn()
                    .map(|_| ())
                    .map_err(|e| e.to_string())
            }
        });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| match res {
                    Ok(()) => this.push_toast(
                        format!("Opened {} in IDE", root.display()),
                        crate::ui::components::status_center::ToastSeverity::Info,
                        cx,
                    ),
                    Err(e) => {
                        this.push_toast(
                            format!("Could not launch IDE (`code`): {e}"),
                            crate::ui::components::status_center::ToastSeverity::Warning,
                            cx,
                        );
                    }
                });
            })
            .detach();
    }

    /// Navigate the active pane to the application's log/config directory (creating `logs/` if needed).
    pub fn open_log_file_location(&mut self, cx: &mut Context<Self>) {
        let cfg_path = crate::config::config::AppConfig::config_path();
        let base_dir = cfg_path
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(std::env::temp_dir);
        let logs_dir = base_dir.join("logs");
        let target = if logs_dir.is_dir() {
            logs_dir
        } else {
            let _ = std::fs::create_dir_all(&logs_dir);
            if logs_dir.is_dir() { logs_dir } else { base_dir }
        };
        self.navigate(crate::core::path_util::FilesPath::from(target), cx);
    }

}
