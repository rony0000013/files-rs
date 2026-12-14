use super::*;

impl crate::ui::components::dialogs::DialogsView {
    pub(super) fn build_tags_settings(
        config: &crate::config::config::AppConfig,
        data: &SettingsPreReadData,
        view: Entity<crate::app::AppWindow>,
    ) -> Div {
        let v_new_btn = view.clone();
        let header_btn = Self::build_compact_btn("\u{E710} New tag", true, move |_, _, cx| {
            v_new_btn.update(cx, |this, cx| {
                this.state.settings_ui.is_creating_tag = true;
                this.state.settings_ui.new_tag_name = "New Tag".to_string();
                this.state
                    .settings_ui
                    .new_tag_input
                    .set_text_and_cursor_end("New Tag");
                this.state.settings_ui.new_tag_input.select_all();
                this.state.settings_ui.search_focused = false;
                this.state.settings_ui.actions_search_focused = false;
                cx.notify();
            });
        });

        let palette: &[(&str, u32)] = &[
            ("#E81123", 0xE81123),
            ("#FF8C00", 0xFF8C00),
            ("#FFB900", 0xFFB900),
            ("#107C10", 0x107C10),
            ("#00B7C3", 0x00B7C3),
            ("#0078D4", 0x0078D4),
            ("#881798", 0x881798),
            ("#E3008C", 0xE3008C),
        ];

        let mut tag_rows: Vec<AnyElement> = Vec::new();

        if data.ui_state.is_creating_tag {
            let v_create = view.clone();
            let v_cancel = view.clone();
            let cur_color = data.ui_state.new_tag_color.clone();
            let cur_name = data.ui_state.new_tag_name.clone();

            let mut swatches = div().flex().flex_row().items_center().gap(px(6.0));
            for &(hex_str, rgb_val) in palette {
                let v = view.clone();
                let h = hex_str.to_string();
                let selected = cur_color.eq_ignore_ascii_case(hex_str);
                swatches = swatches.child(
                    div()
                        .w(px(20.0))
                        .h(px(20.0))
                        .rounded(px(10.0))
                        .bg(rgb(rgb_val))
                        .border(px(if selected { 2.5 } else { 1.0 }))
                        .border_color(if selected {
                            rgb(0xFFFFFF)
                        } else {
                            rgba(0x00000066u32)
                        })
                        .cursor_pointer()
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            v.update(cx, |this, cx| {
                                this.state.settings_ui.new_tag_color = h.clone();
                                cx.notify();
                            });
                        }),
                );
            }

            let preset_names = ["Project", "Review", "Urgent", "Design", "Client", "Reference"];
            let mut name_cycle = div().flex().flex_row().gap(px(4.0));
            for pn in preset_names {
                let v = view.clone();
                let pn_s = pn.to_string();
                name_cycle = name_cycle.child(Self::build_compact_btn(
                    pn,
                    cur_name == pn,
                    move |_, _, cx| {
                        v.update(cx, |this, cx| {
                            this.state.settings_ui.new_tag_name = pn_s.clone();
                            this.state.settings_ui.new_tag_input.set_text_and_cursor_end(pn_s.clone());
                            cx.notify();
                        });
                    },
                ));
            }

            tag_rows.push(
                div()
                    .w_full()
                    .px(px(20.0))
                    .py(px(12.0))
                    .bg(rgba(0x0078D418u32))
                    .border_t(px(1.0))
                    .border_color(rgba(0x60CDFF55u32))
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(12.0))
                                    .child(
                                        div()
                                            .w(px(190.0))
                                            .child(render_text_input(
                                                "settings-new-tag-input",
                                                &data.ui_state.new_tag_input,
                                                "Tag name...",
                                                !data.ui_state.search_focused
                                                    && !data.ui_state.actions_search_focused,
                                                false,
                                                TextInputMode::SingleLine,
                                                TextInputStyle::compact_search(),
                                                view.clone(),
                                                Rc::new(|app| {
                                                    Some(&mut app.state.settings_ui.new_tag_input)
                                                }),
                                                Some(Rc::new(|app, _win, _cx| {
                                                    app.state.settings_ui.search_focused = false;
                                                    app.state.settings_ui.actions_search_focused =
                                                        false;
                                                })),
                                            )),
                                    )
                                    .child(swatches),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .gap(px(6.0))
                                    .child(Self::build_compact_btn("Create", true, move |_, _, cx| {
                                        v_create.update(cx, |this, cx| {
                                            this.commit_create_tag(cx);
                                        });
                                    }))
                                    .child(Self::build_compact_btn("Cancel", false, move |_, _, cx| {
                                        v_cancel.update(cx, |this, cx| {
                                            this.state.settings_ui.is_creating_tag = false;
                                            cx.notify();
                                        });
                                    })),
                            ),
                    )
                    .child(name_cycle)
                    .into_any_element(),
            );
        }

        for tag_def in config.tag_definitions.iter() {
            let rgb_val = parse_hex_rgb(&tag_def.color);
            let count = data.tag_counts.get(&tag_def.name).copied().unwrap_or(0);
            let tag_name_for_filter = tag_def.name.clone();
            let v_filter = view.clone();
            let v_delete = view.clone();
            let tag_name_for_ops = tag_def.name.clone();

            let mut row_swatches = div().flex().flex_row().items_center().gap(px(4.0));
            for &(hex_str, swatch_rgb) in palette {
                let v = view.clone();
                let h = hex_str.to_string();
                let tag_for_swatch = tag_name_for_ops.clone();
                let is_cur = tag_def.color.eq_ignore_ascii_case(hex_str);
                row_swatches = row_swatches.child(
                    div()
                        .w(px(14.0))
                        .h(px(14.0))
                        .rounded(px(7.0))
                        .bg(rgb(swatch_rgb))
                        .border(px(if is_cur { 2.0 } else { 1.0 }))
                        .border_color(if is_cur {
                            rgb(0xFFFFFF)
                        } else {
                            rgba(0x00000044u32)
                        })
                        .cursor_pointer()
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            v.update(cx, |this, cx| {
                                this.update_tag_color(tag_for_swatch.clone(), h.clone(), cx);
                            });
                        }),
                );
            }

            tag_rows.push(
                div()
                    .w_full()
                    .min_h(px(48.0))
                    .px(px(20.0))
                    .py(px(8.0))
                    .border_t(px(1.0))
                    .border_color(rgba(UiConstants::CARD_STROKE_RGBA))
                    .bg(rgba(0x00000014u32))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .text_size(px(15.0))
                                    .font_family(UiConstants::FONT_ICONS)
                                    .text_color(rgb(rgb_val))
                                    .child("\u{E8EC}"),
                            )
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight(500.0))
                                    .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                                    .child(tag_def.name.clone()),
                            )
                            .child(
                                div()
                                    .px(px(6.0))
                                    .py(px(1.5))
                                    .rounded(px(10.0))
                                    .bg(rgba(0xFFFFFF10u32))
                                    .text_size(px(11.0))
                                    .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                                    .child(format!("{} items", count)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(12.0))
                            .child(row_swatches)
                            .child(Self::build_compact_btn(
                                "Search Tag",
                                false,
                                move |_, _, cx| {
                                    let t = tag_name_for_filter.clone();
                                    v_filter.update(cx, |this, cx| {
                                        this.activate_omnibar_search_mode(cx);
                                        let q = format!("tag:{}", t);
                                        this.state.nav_bar.set_active_text(q.clone(), false);
                                        this.start_search(q, cx);
                                    });
                                },
                            ))
                            .child(Self::build_compact_btn(
                                "Delete",
                                false,
                                move |_, _, cx| {
                                    let tag_for_delete = tag_name_for_ops.clone();
                                    v_delete.update(cx, |this, cx| {
                                        this.delete_tag_definition(tag_for_delete.clone(), cx);
                                    });
                                },
                            )),
                    )
                    .into_any_element(),
            );
        }

        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(Self::settings_expander(
                "tags_list",
                data.ui_state.is_expanded("tags_list"),
                "\u{E8EC}",
                "File tags",
                Some("Create, recolor, and manage tags for organizing files and folders"),
                Some(header_btn.into_any_element()),
                tag_rows,
                view,
            ))
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 7. TOOLBAR PAGE (Files-community ToolbarCustomizationPage.xaml parity)
    // ─────────────────────────────────────────────────────────────────────────

    pub(super) fn build_toolbar_settings(
        config: &crate::config::config::AppConfig,
        data: &SettingsPreReadData,
        view: Entity<crate::app::AppWindow>,
    ) -> Div {
        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(Self::settings_card(
                Some("\u{E712}"),
                "Show inner command bar ribbon",
                Some("Display the contextual toolbar ribbon directly above the file view"),
                Self::settings_toggle_switch(
                    config.appearance.show_toolbar,
                    "show_toolbar",
                    view.clone(),
                ),
            ))
            .child(Self::settings_card(
                Some("\u{E8D2}"),
                "Show command labels on toolbar",
                Some("Display text labels next to icons in the top ribbon (Files-community DefaultLabelPosition=Right)"),
                Self::settings_toggle_switch(
                    config.appearance.show_toolbar_labels,
                    "show_toolbar_labels",
                    view.clone(),
                ),
            ))
            .child(Self::settings_section_heading("Always Visible Context Commands"))
            .child(Self::settings_card(
                Some("\u{E710}"),
                "New Item button (New Folder / File / Archive / Shortcut)",
                None,
                Self::settings_toggle_switch(
                    data.toolbar_new_folder,
                    "toolbar_new_folder",
                    view.clone(),
                ),
            ))
            .child(Self::settings_card(
                Some("\u{E8C6}"),
                "Cut (Ctrl+X)",
                None,
                Self::settings_toggle_switch(data.toolbar_cut, "toolbar_cut", view.clone()),
            ))
            .child(Self::settings_card(
                Some("\u{E8C8}"),
                "Copy (Ctrl+C)",
                None,
                Self::settings_toggle_switch(data.toolbar_copy, "toolbar_copy", view.clone()),
            ))
            .child(Self::settings_card(
                Some("\u{E77F}"),
                "Paste (Ctrl+V)",
                None,
                Self::settings_toggle_switch(data.toolbar_paste, "toolbar_paste", view.clone()),
            ))
            .child(Self::settings_card(
                Some("\u{E8AC}"),
                "Rename (F2)",
                None,
                Self::settings_toggle_switch(data.toolbar_rename, "toolbar_rename", view.clone()),
            ))
            .child(Self::settings_card(
                Some("\u{E74D}"),
                "Delete (Del)",
                None,
                Self::settings_toggle_switch(data.toolbar_delete, "toolbar_delete", view.clone()),
            ))
            .child(Self::settings_section_heading("Right-Side View & Pane Commands"))
            .child(Self::settings_card(
                Some("\u{E890}"),
                "Details & Preview InfoPane toggle button",
                None,
                Self::settings_toggle_switch(
                    data.toolbar_preview_pane,
                    "toolbar_preview_pane",
                    view,
                ),
            ))
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 8. DEV TOOLS PAGE (Files-community DevToolsPage.xaml parity)
    // ─────────────────────────────────────────────────────────────────────────

    pub(super) fn build_devtools_settings(
        config: &crate::config::config::AppConfig,
        data: &SettingsPreReadData,
        view: Entity<crate::app::AppWindow>,
    ) -> Div {
        let ide_presets = [
            ("Visual Studio Code", "code"),
            ("Zed", "zed"),
            ("Cursor", "cursor"),
            ("RustRover", "rustrover"),
            ("Visual Studio", "devenv"),
            ("Neovim", "nvim"),
        ];
        let mut preset_pills = div().flex().flex_row().gap(px(4.0)).flex_wrap();
        for (name, path) in ide_presets {
            let v = view.clone();
            let n_s = name.to_string();
            let p_s = path.to_string();
            let is_sel = config.devtools.ide_path == path;
            preset_pills = preset_pills.child(Self::build_compact_btn(
                name,
                is_sel,
                move |_, _, cx| {
                    v.update(cx, |this, cx| {
                        this.state.settings.update(cx, |s, _| {
                            s.config.devtools.ide_name = n_s.clone();
                            s.config.devtools.ide_path = p_s.clone();
                            let _ = s.config.save();
                        });
                        cx.notify();
                    });
                },
            ));
        }

        let v_test_ide = view.clone();
        let ide_items: Vec<AnyElement> = vec![
            Self::settings_expander_row(
                "Code editor / IDE preset",
                Some(&format!(
                    "Name: {} • Command/Path: {}",
                    config.devtools.ide_name, config.devtools.ide_path
                )),
                preset_pills,
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Test IDE integration",
                Some("Launch the configured IDE in the active folder to verify your PATH"),
                Self::build_compact_btn("Test Integration \u{E8A7}", false, move |_, _, cx| {
                    v_test_ide.update(cx, |this, cx| {
                        this.open_in_ide(None, cx);
                    });
                }),
            )
            .into_any_element(),
        ];

        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(Self::settings_expander(
                "devtools_ide",
                data.ui_state.is_expanded("devtools_ide"),
                "\u{E7AC}",
                "Display Open in IDE button",
                Some("Configure when the Open in IDE button appears and which editor it launches"),
                Some(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(4.0))
                        .child(Self::build_compact_btn(
                            "Always",
                            config.devtools.open_in_ide_visibility == "always",
                            {
                                let v = view.clone();
                                move |_, _, cx| {
                                    v.update(cx, |this, cx| {
                                        this.set_string_setting(
                                            "open_in_ide_visibility",
                                            "always".to_string(),
                                            cx,
                                        );
                                    });
                                }
                            },
                        ))
                        .child(Self::build_compact_btn(
                            "Git repositories",
                            config.devtools.open_in_ide_visibility == "git_only",
                            {
                                let v = view.clone();
                                move |_, _, cx| {
                                    v.update(cx, |this, cx| {
                                        this.set_string_setting(
                                            "open_in_ide_visibility",
                                            "git_only".to_string(),
                                            cx,
                                        );
                                    });
                                }
                            },
                        ))
                        .child(Self::build_compact_btn(
                            "Never",
                            config.devtools.open_in_ide_visibility == "never",
                            {
                                let v = view.clone();
                                move |_, _, cx| {
                                    v.update(cx, |this, cx| {
                                        this.set_string_setting(
                                            "open_in_ide_visibility",
                                            "never".to_string(),
                                            cx,
                                        );
                                    });
                                }
                            },
                        ))
                        .into_any_element(),
                ),
                ide_items,
                view.clone(),
            ))
            .child(Self::settings_card(
                Some("\u{E756}"),
                "Default terminal application",
                Some("Terminal launched by \"Open in Terminal\" (Ctrl+`)"),
                div()
                    .flex()
                    .flex_row()
                    .gap(px(4.0))
                    .child(Self::build_compact_btn(
                        "Windows Terminal",
                        matches!(
                            config.terminal_app,
                            crate::core::terminal_service::TerminalType::WindowsTerminal
                        ),
                        {
                            let v = view.clone();
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.state.settings.update(cx, |s, _| {
                                        s.config.terminal_app =
                                            crate::core::terminal_service::TerminalType::WindowsTerminal;
                                        let _ = s.config.save();
                                    });
                                    cx.notify();
                                });
                            }
                        },
                    ))
                    .child(Self::build_compact_btn(
                        "PowerShell",
                        matches!(
                            config.terminal_app,
                            crate::core::terminal_service::TerminalType::PowerShell
                        ),
                        {
                            let v = view.clone();
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.state.settings.update(cx, |s, _| {
                                        s.config.terminal_app =
                                            crate::core::terminal_service::TerminalType::PowerShell;
                                        let _ = s.config.save();
                                    });
                                    cx.notify();
                                });
                            }
                        },
                    ))
                    .child(Self::build_compact_btn(
                        "Command Prompt",
                        matches!(
                            config.terminal_app,
                            crate::core::terminal_service::TerminalType::CommandPrompt
                        ),
                        {
                            let v = view.clone();
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.state.settings.update(cx, |s, _| {
                                        s.config.terminal_app =
                                            crate::core::terminal_service::TerminalType::CommandPrompt;
                                        let _ = s.config.save();
                                    });
                                    cx.notify();
                                });
                            }
                        },
                    )),
            ))
            .child(Self::settings_card(
                Some("\u{E9D9}"),
                "GPU & Thumbnail Cache Diagnostics",
                Some(&format!(
                    "LRU Icon Cache: {} / {} entries • GPU Texture Pool: {} • Target: 120–144 FPS (< 6.94 ms frame time)",
                    data.cached_icon_count,
                    data.ram_thumb_cap,
                    data.gpu_thumb_cap
                )),
                Self::settings_toggle_switch(
                    config.devtools.show_fps_telemetry,
                    "show_fps_telemetry",
                    view,
                ),
            ))
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 9. ADVANCED PAGE (Files-community AdvancedPage.xaml parity)
    // ─────────────────────────────────────────────────────────────────────────

}
