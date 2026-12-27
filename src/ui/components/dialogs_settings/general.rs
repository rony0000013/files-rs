use super::*;

impl crate::ui::components::dialogs::DialogsView {
    pub(super) fn build_general_settings(
        config: &crate::config::config::AppConfig,
        data: &SettingsPreReadData,
        view: Entity<crate::app::AppWindow>,
    ) -> Div {
        let locales = [
            ("en", "English (US)"),
            ("es", "Español"),
            ("fr", "Français"),
            ("de", "Deutsch"),
            ("ja", "日本語"),
            ("zh-CN", "简体中文"),
            ("pt-BR", "Português (BR)"),
        ];
        let mut locale_pills = div().flex().flex_row().gap(px(4.0)).flex_wrap();
        for (code, label) in locales {
            let v = view.clone();
            let c_str = code.to_string();
            let is_sel = config.preferences.locale == code;
            locale_pills = locale_pills.child(Self::build_compact_btn(
                label,
                is_sel,
                move |_, _, cx| {
                    v.update(cx, |this, cx| {
                        this.set_string_setting("locale", c_str.clone(), cx);
                    });
                },
            ));
        }

        let date_formats = [
            ("application", "Application (Relative)"),
            ("system", "System (2026-10-23 14:30)"),
            ("iso8601", "ISO 8601"),
            ("universal", "Universal"),
        ];
        let mut date_pills = div().flex().flex_row().gap(px(4.0)).flex_wrap();
        for (code, label) in date_formats {
            let v = view.clone();
            let c_str = code.to_string();
            let is_sel = config.preferences.date_format == code;
            date_pills = date_pills.child(Self::build_compact_btn(
                label,
                is_sel,
                move |_, _, cx| {
                    v.update(cx, |this, cx| {
                        this.set_string_setting("date_format", c_str.clone(), cx);
                    });
                },
            ));
        }

        // Startup Settings Expander
        let startup_modes = [
            ("new_tab", "Open a new tab"),
            ("continue_session", "Continue where you left off"),
            ("specific_pages", "Open specific page(s)"),
        ];
        let mut startup_pills = div().flex().flex_row().gap(px(4.0)).flex_wrap();
        for (code, label) in startup_modes {
            let v = view.clone();
            let c_str = code.to_string();
            let is_sel = config.session.startup_mode == code;
            startup_pills = startup_pills.child(Self::build_compact_btn(
                label,
                is_sel,
                move |_, _, cx| {
                    v.update(cx, |this, cx| {
                        this.set_string_setting("startup_mode", c_str.clone(), cx);
                    });
                },
            ));
        }

        let mut startup_items: Vec<AnyElement> = vec![Self::settings_expander_row(
            "Open tab in existing instance",
            Some("Reuse the running Files-Rust window when opening folders from external apps"),
            Self::settings_toggle_switch(
                config.session.open_tab_in_existing_instance,
                "open_tab_in_existing_instance",
                view.clone(),
            ),
        )
        .into_any_element()];

        if config.session.startup_mode == "specific_pages" {
            let v_add_home = view.clone();
            let v_add_cur = view.clone();
            startup_items.push(
                Self::settings_expander_row(
                    "Startup pages",
                    Some(&format!(
                        "Configured: {}",
                        if config.session.startup_pages.is_empty() {
                            "Home".to_string()
                        } else {
                            config.session.startup_pages.join(", ")
                        }
                    )),
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(6.0))
                        .child(Self::build_compact_btn(
                            "+ Add Home",
                            false,
                            move |_, _, cx| {
                                v_add_home.update(cx, |this, cx| {
                                    this.add_startup_page("Home".to_string(), cx);
                                });
                            },
                        ))
                        .child(Self::build_compact_btn(
                            "+ Add Current Folder",
                            false,
                            move |_, _, cx| {
                                v_add_cur.update(cx, |this, cx| {
                                    let p = this
                                        .state
                                        .main_view
                                        .primary_path
                                        .to_string_lossy()
                                        .to_string();
                                    this.add_startup_page(p, cx);
                                });
                            },
                        )),
                )
                .into_any_element(),
            );
        }

        // Widgets Expander
        let widgets_items: Vec<AnyElement> = vec![
            Self::settings_expander_row(
                "Quick Access",
                Some("Display pinned folders and libraries on the Home page"),
                Self::settings_toggle_switch(
                    config.home_widgets.show_quick_access,
                    "widget_quick_access",
                    view.clone(),
                ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Drives",
                Some("Display local, removable, and cloud storage drives with capacity bars"),
                Self::settings_toggle_switch(
                    config.home_widgets.show_drives,
                    "widget_drives",
                    view.clone(),
                ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Network Locations",
                Some("Display mapped SMB shares and network locations"),
                Self::settings_toggle_switch(
                    config.home_widgets.show_network_locations,
                    "widget_network",
                    view.clone(),
                ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "File Tags",
                Some("Display tagged file containers grouped by tag color"),
                Self::settings_toggle_switch(
                    config.home_widgets.show_file_tags,
                    "widget_file_tags",
                    view.clone(),
                ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Recent Files",
                Some("Display recently accessed files on the Home page"),
                Self::settings_toggle_switch(
                    config.home_widgets.show_recent_files,
                    "widget_recent_files",
                    view.clone(),
                ),
            )
            .into_any_element(),
        ];

        // Context Menu Options Expander
        let ctx_items: Vec<AnyElement> = vec![
            Self::settings_expander_row(
                "Show \"Open in new tab\"",
                None,
                Self::settings_toggle_switch(
                    config.preferences.ctx_show_open_in_new_tab,
                    "ctx_show_open_in_new_tab",
                    view.clone(),
                ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Show \"Open in new window\"",
                None,
                Self::settings_toggle_switch(
                    config.preferences.ctx_show_open_in_new_window,
                    "ctx_show_open_in_new_window",
                    view.clone(),
                ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Show \"Open in new pane\"",
                None,
                Self::settings_toggle_switch(
                    config.preferences.ctx_show_open_in_new_pane,
                    "ctx_show_open_in_new_pane",
                    view.clone(),
                ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Show \"Copy path\"",
                None,
                Self::settings_toggle_switch(
                    config.preferences.ctx_show_copy_path,
                    "ctx_show_copy_path",
                    view.clone(),
                ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Show \"Create folder with selection\"",
                None,
                Self::settings_toggle_switch(
                    config.preferences.ctx_show_create_folder_with_selection,
                    "ctx_show_create_folder_with_selection",
                    view.clone(),
                ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Show \"Create shortcut\"",
                None,
                Self::settings_toggle_switch(
                    config.preferences.ctx_show_create_shortcut,
                    "ctx_show_create_shortcut",
                    view.clone(),
                ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Show \"Pin to Sidebar\"",
                None,
                Self::settings_toggle_switch(
                    config.preferences.ctx_show_pin_to_sidebar,
                    "ctx_show_pin_to_sidebar",
                    view.clone(),
                ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Show compression options (Compress / Extract)",
                None,
                Self::settings_toggle_switch(
                    config.preferences.ctx_show_compression_options,
                    "ctx_show_compression_options",
                    view.clone(),
                ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Show \"Send To\" menu",
                None,
                Self::settings_toggle_switch(
                    config.preferences.ctx_show_send_to,
                    "ctx_show_send_to",
                    view.clone(),
                ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Show \"Open in Terminal\"",
                None,
                Self::settings_toggle_switch(
                    config.preferences.ctx_show_open_terminal,
                    "ctx_show_open_terminal",
                    view.clone(),
                ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Show \"Edit file tags\" menu",
                None,
                Self::settings_toggle_switch(
                    config.preferences.ctx_show_edit_tags,
                    "ctx_show_edit_tags",
                    view.clone(),
                ),
            )
            .into_any_element(),
        ];

        let mut page = div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(Self::settings_card(
                Some("\u{F2B7}"),
                "Language",
                Some("Display language for the application interface"),
                locale_pills,
            ))
            .child(Self::settings_card(
                Some("\u{EC92}"),
                "Date format",
                Some("Yesterday • Friday, October 23, 2026"),
                date_pills,
            ))
            .child(Self::settings_expander(
                "general_startup",
                data.ui_state.is_expanded("general_startup"),
                "\u{E7E8}",
                "Startup settings",
                Some("Choose what happens when launching Files"),
                Some(startup_pills.into_any_element()),
                startup_items,
                view.clone(),
            ))
            .child(Self::settings_card(
                Some("\u{E8AB}"),
                "Always switch to newly opened tab",
                Some("Immediately focus new tabs when opening folders in a new tab"),
                Self::settings_toggle_switch(
                    config.session.always_switch_to_new_tab,
                    "always_switch_to_new_tab",
                    view.clone(),
                ),
            ))
            .child(Self::settings_card(
                Some("\u{E8AB}"),
                "Cycle tabs in recently-used order (Ctrl+Tab)",
                Some("Switch tabs in MRU order instead of left-to-right sequential order"),
                Self::settings_toggle_switch(
                    config.session.mru_tab_cycle,
                    "mru_tab_cycle",
                    view.clone(),
                ),
            ))
            .child(Self::settings_expander(
                "general_widgets",
                data.ui_state.is_expanded("general_widgets"),
                "\u{F246}",
                "Widgets",
                Some("Manage which widget sections appear on the Home page"),
                None,
                widgets_items,
                view.clone(),
            ));

        page = page
            // Dual Pane
            .child(Self::settings_section_heading("Dual Pane"))
            .child(Self::settings_card(
                Some("\u{E89F}"),
                "Always open new tabs in dual pane mode",
                Some("Automatically split new tabs into Primary and Secondary panes"),
                Self::settings_toggle_switch(
                    config.view.always_open_dual_pane_in_new_tab,
                    "always_open_dual_pane_in_new_tab",
                    view.clone(),
                ),
            ))
            .child(Self::settings_card(
                Some("\u{E784}"),
                "Dual pane split direction",
                Some("Choose side-by-side (vertical divider) or stacked (horizontal divider)"),
                div()
                    .flex()
                    .flex_row()
                    .gap(px(4.0))
                    .child(Self::build_compact_btn(
                        "Side-by-Side (Vertical)",
                        config.session.pane_layout != "horizontal",
                        {
                            let v = view.clone();
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.state.main_view.dual_pane_split =
                                        crate::ui::views::main_view::DualPaneSplit::Horizontal;
                                    this.set_string_setting(
                                        "pane_layout",
                                        "vertical".to_string(),
                                        cx,
                                    );
                                });
                            }
                        },
                    ))
                    .child(Self::build_compact_btn(
                        "Top-and-Bottom (Horizontal)",
                        config.session.pane_layout == "horizontal",
                        {
                            let v = view.clone();
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.state.main_view.dual_pane_split =
                                        crate::ui::views::main_view::DualPaneSplit::Vertical;
                                    this.set_string_setting(
                                        "pane_layout",
                                        "horizontal".to_string(),
                                        cx,
                                    );
                                });
                            }
                        },
                    )),
            ));

        page
            // Right-Click Menu
            .child(Self::settings_section_heading("Right-click menu"))
            .child(Self::settings_card(
                Some("\u{E74C}"),
                "Context menu presentation style",
                Some("Choose between Files modern flyout menu, expanded inline menu, or native Windows shell menu"),
                div()
                    .flex()
                    .flex_row()
                    .gap(px(4.0))
                    .child(Self::build_compact_btn(
                        "Files style",
                        config.preferences.context_menu_style == ContextMenuStyle::Files,
                        {
                            let v = view.clone();
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.set_context_menu_style(ContextMenuStyle::Files, cx);
                                });
                            }
                        },
                    ))
                    .child(Self::build_compact_btn(
                        "Expanded",
                        config.preferences.context_menu_style == ContextMenuStyle::Expanded,
                        {
                            let v = view.clone();
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.set_context_menu_style(ContextMenuStyle::Expanded, cx);
                                });
                            }
                        },
                    ))
                    .child(Self::build_compact_btn(
                        "Windows classic",
                        config.preferences.context_menu_style == ContextMenuStyle::WindowsClassic,
                        {
                            let v = view.clone();
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.set_context_menu_style(
                                        ContextMenuStyle::WindowsClassic,
                                        cx,
                                    );
                                });
                            }
                        },
                    )),
            ))
            .child(Self::settings_expander(
                "general_context_menu",
                data.ui_state.is_expanded("general_context_menu"),
                "\u{E74C}",
                "Context menu options",
                Some("Show or hide specific actions in the right-click context menu"),
                None,
                ctx_items,
                view.clone(),
            ))
            .child(Self::settings_card(
                Some("\u{E712}"),
                "Move shell extensions into a sub menu",
                Some("Keep third-party Windows shell extensions grouped inside \"Show more options\""),
                Self::settings_toggle_switch(
                    config.preferences.move_shell_extensions_to_submenu,
                    "move_shell_extensions_to_submenu",
                    view.clone(),
                ),
            ))
            // Properties Dialog
            .child(Self::settings_section_heading("Properties dialog"))
            .child(Self::settings_card(
                Some("\u{E946}"),
                "Properties dialog style",
                Some("Choose between the modern redesigned Files properties panel or revert to the original Windows properties dialog"),
                div()
                    .flex()
                    .flex_row()
                    .gap(px(4.0))
                    .child(Self::build_compact_btn(
                        "Files modern",
                        !config.preferences.use_classic_properties_dialog,
                        {
                            let v = view.clone();
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.set_use_classic_properties_dialog(false, cx);
                                });
                            }
                        },
                    ))
                    .child(Self::build_compact_btn(
                        "Windows classic (Original)",
                        config.preferences.use_classic_properties_dialog,
                        {
                            let v = view.clone();
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.set_use_classic_properties_dialog(true, cx);
                                });
                            }
                        },
                    )),
            ))
            .child(Self::settings_card(
                Some("\u{E8A7}"),
                "Open properties in a separate window",
                Some("Show the modern Properties panel in its own OS window instead of an in-app modal"),
                Self::settings_toggle_switch(
                    config.preferences.open_properties_in_separate_window,
                    "open_properties_in_separate_window",
                    view.clone(),
                ),
            ))
            // Permissions & Elevation
            .child(Self::settings_section_heading("Permissions & Elevation"))
            .child(Self::settings_card(
                Some("\u{E83D}"),
                "Always run as Administrator (UAC on launch)",
                Some(if crate::platform::shell::is_process_elevated() {
                    "Currently running as Administrator. Protected folders & files are unlocked."
                } else {
                    "When off, Files asks for UAC permission once per exploration window when opening a protected folder."
                }),
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .children(if !crate::platform::shell::is_process_elevated() {
                        let v_elev = view.clone();
                        vec![Self::build_compact_btn(
                            "Restart as Admin",
                            false,
                            move |_, _, cx| {
                                v_elev.update(cx, |this, cx| {
                                    let p = this.state.main_view.primary_path.as_path().to_path_buf();
                                    this.relaunch_as_admin_at(Some(p), cx);
                                });
                            },
                        )
                        .into_any_element()]
                    } else {
                        vec![]
                    })
                    .child(Self::settings_toggle_switch(
                        config.preferences.always_run_as_admin,
                        "always_run_as_admin",
                        view.clone(),
                    )),
            ))
            // Terminal
            .child(Self::settings_section_heading("Terminal"))
            .child(Self::settings_card(
                Some("\u{E756}"),
                "Default terminal application",
                Some("Choose which terminal opens for \"Open in Terminal\" and Ctrl+`"),
                {
                    use crate::core::terminal_service::TerminalType;
                    let presets: Vec<(TerminalType, &str)> = vec![
                        (TerminalType::WindowsTerminal, "Windows Terminal"),
                        (TerminalType::PowerShell, "PowerShell"),
                        (TerminalType::PowerShell7Core, "PowerShell 7"),
                        (TerminalType::Cmd, "CMD"),
                        (TerminalType::GitBash, "Git Bash"),
                        (TerminalType::Wsl, "WSL"),
                        (TerminalType::WezTerm, "WezTerm"),
                        (TerminalType::Alacritty, "Alacritty"),
                    ];
                    let is_custom = matches!(config.terminal_app, TerminalType::Custom { .. });
                    let mut pills = div().flex().flex_row().flex_wrap().gap(px(4.0)).max_w(px(440.0)).justify_end();
                    for (term, label) in presets {
                        let is_sel = std::mem::discriminant(&config.terminal_app)
                            == std::mem::discriminant(&term)
                            || (matches!(term, TerminalType::Cmd)
                                && matches!(config.terminal_app, TerminalType::CommandPrompt));
                        let v = view.clone();
                        pills = pills.child(Self::build_compact_btn(
                            label,
                            is_sel,
                            move |_, _, cx| {
                                let t = term.clone();
                                v.update(cx, |this, cx| {
                                    this.state.settings_ui.terminal_focused_field = None;
                                    this.set_terminal_app(t, cx);
                                });
                            },
                        ));
                    }
                    let v_custom = view.clone();
                    let cur_custom = match &config.terminal_app {
                        TerminalType::Custom { path, args } => (path.clone(), args.clone()),
                        _ => (
                            data.ui_state.custom_terminal_path.text.clone(),
                            data.ui_state.custom_terminal_args.text.clone(),
                        ),
                    };
                    pills = pills.child(Self::build_compact_btn(
                        "Custom",
                        is_custom,
                        move |_, _, cx| {
                            let (p, a) = cur_custom.clone();
                            v_custom.update(cx, |this, cx| {
                                this.state.settings_ui.custom_terminal_path.set_text(p.clone());
                                this.state.settings_ui.custom_terminal_args.set_text(a.clone());
                                this.set_terminal_app(
                                    TerminalType::Custom { path: p, args: a },
                                    cx,
                                );
                            });
                        },
                    ));
                    pills
                },
            ))
            .children(if matches!(
                config.terminal_app,
                crate::core::terminal_service::TerminalType::Custom { .. }
            ) {
                let path_focused = data.ui_state.terminal_focused_field.as_deref() == Some("path");
                let args_focused = data.ui_state.terminal_focused_field.as_deref() == Some("args");
                let path_input = {
                    let mut st = data.ui_state.custom_terminal_path.clone();
                    if st.text.is_empty()
                        && let crate::core::terminal_service::TerminalType::Custom { ref path, .. } =
                            config.terminal_app
                    {
                        st.set_text(path.clone());
                    }
                    div()
                        .w(px(280.0))
                        .cursor_text()
                        .child(render_text_input(
                            "settings-custom-terminal-path",
                            &st,
                            "e.g. C:\\Program Files\\WezTerm\\wezterm-gui.exe",
                            path_focused,
                            false,
                            TextInputMode::SingleLine,
                            TextInputStyle::dialog(),
                            view.clone(),
                            Rc::new(|app| Some(&mut app.state.settings_ui.custom_terminal_path)),
                            Some(Rc::new(|app, _win, _cx| {
                                app.state.settings_ui.search_focused = false;
                                app.state.settings_ui.actions_search_focused = false;
                                app.state.settings_ui.ide_focused_field = None;
                                app.state.settings_ui.terminal_focused_field =
                                    Some("path".to_string());
                            })),
                        ))
                };
                let args_input = {
                    let mut st = data.ui_state.custom_terminal_args.clone();
                    if st.text.is_empty()
                        && let crate::core::terminal_service::TerminalType::Custom { ref args, .. } =
                            config.terminal_app
                    {
                        st.set_text(args.clone());
                    }
                    div()
                        .w(px(280.0))
                        .cursor_text()
                        .child(render_text_input(
                            "settings-custom-terminal-args",
                            &st,
                            "Optional, e.g. start --cwd {dir}",
                            args_focused,
                            false,
                            TextInputMode::SingleLine,
                            TextInputStyle::dialog(),
                            view.clone(),
                            Rc::new(|app| Some(&mut app.state.settings_ui.custom_terminal_args)),
                            Some(Rc::new(|app, _win, _cx| {
                                app.state.settings_ui.search_focused = false;
                                app.state.settings_ui.actions_search_focused = false;
                                app.state.settings_ui.ide_focused_field = None;
                                app.state.settings_ui.terminal_focused_field =
                                    Some("args".to_string());
                            })),
                        ))
                };
                let v_test = view.clone();
                vec![
                    Self::settings_card(
                        None,
                        "Custom terminal executable",
                        Some("Full path or executable name available in PATH"),
                        path_input,
                    )
                    .into_any_element(),
                    Self::settings_card(
                        None,
                        "Custom terminal arguments",
                        Some("Optional arguments. Use {dir} for the current folder path"),
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(args_input)
                            .child(Self::build_compact_btn(
                                "Test",
                                false,
                                move |_, _, cx| {
                                    v_test.update(cx, |this, cx| {
                                        this.apply_custom_terminal_settings(cx);
                                        this.open_terminal_at_current(cx);
                                    });
                                },
                            )),
                    )
                    .into_any_element(),
                ]
            } else {
                vec![]
            })
            // Scrolling
            .child(Self::settings_section_heading("Scrolling"))
            .child(Self::settings_card(
                Some("\u{EC8F}"),
                "Enable smooth scrolling",
                Some("Use display-refresh-rate spring physics for smooth scrolling"),
                Self::settings_toggle_switch(
                    config.preferences.enable_smooth_scrolling,
                    "enable_smooth_scrolling",
                    view.clone(),
                ),
            ))
            .child(Self::settings_card(
                Some("\u{ECE7}"),
                "Reverse tab scroll direction",
                Some("Control which direction the mouse wheel scrolls the tab strip"),
                div()
                    .flex()
                    .flex_row()
                    .gap(px(4.0))
                    .child(Self::build_compact_btn(
                        "Down scrolls right",
                        !config.preferences.reverse_tab_scroll_direction,
                        {
                            let v = view.clone();
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    if this
                                        .state
                                        .settings
                                        .read(cx)
                                        .config()
                                        .preferences
                                        .reverse_tab_scroll_direction
                                    {
                                        this.toggle_setting("reverse_tab_scroll_direction", cx);
                                    }
                                });
                            }
                        },
                    ))
                    .child(Self::build_compact_btn(
                        "Down scrolls left",
                        config.preferences.reverse_tab_scroll_direction,
                        {
                            let v = view.clone();
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    if !this
                                        .state
                                        .settings
                                        .read(cx)
                                        .config()
                                        .preferences
                                        .reverse_tab_scroll_direction
                                    {
                                        this.toggle_setting("reverse_tab_scroll_direction", cx);
                                    }
                                });
                            }
                        },
                    )),
            ))
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 2. APPEARANCE PAGE (Files-community AppearancePage.xaml parity)
    // ─────────────────────────────────────────────────────────────────────────

}
