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
