use super::*;

impl crate::ui::components::dialogs::DialogsView {
    pub(super) fn build_actions_settings(
        config: &crate::config::config::AppConfig,
        data: &SettingsPreReadData,
        view: Entity<crate::app::AppWindow>,
    ) -> Div {
        // 1. Mouse Combinations & Click Gestures Expander
        let mouse_items: Vec<AnyElement> = vec![
            Self::settings_expander_row(
                "Keybinding Profile",
                Some("Choose Standard (Explorer), Vim (j/k/h/l, dd, yy, /, :), or Orthodox (F3/F7/F8)"),
                div()
                    .flex()
                    .flex_row()
                    .gap(px(4.0))
                    .flex_wrap()
                    .children(
                        [
                            (crate::config::config::KeybindingProfile::Standard, "Standard"),
                            (crate::config::config::KeybindingProfile::Vim, "Vim"),
                            (crate::config::config::KeybindingProfile::Orthodox, "Orthodox"),
                        ]
                        .into_iter()
                        .map(|(prof, lbl)| {
                            let v = view.clone();
                            let active = config.preferences.keybinding_profile == prof;
                            Self::build_compact_btn(lbl, active, move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.set_keybinding_profile(prof, cx);
                                });
                            })
                        }),
                    ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Custom shell hooks",
                Some(&format!(
                    "{} hook(s) configured (ContextAction & InspectorRow in settings.json)",
                    config.preferences.custom_hooks.len()
                )),
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .flex_wrap()
                    .children(config.preferences.custom_hooks.iter().enumerate().map(|(idx, h)| {
                        let v_rm = view.clone();
                        let label = format!("{} ×", h.name);
                        div()
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(4.0))
                            .bg(rgba(0xFFFFFF12u32))
                            .border(px(1.0))
                            .border_color(rgba(UiConstants::CARD_STROKE_RGBA))
                            .text_size(px(11.5))
                            .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgba(0xC42B1C55u32)))
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                v_rm.update(cx, |this, cx| {
                                    this.remove_custom_hook(idx, cx);
                                });
                            })
                            .child(label)
                    }))
                    .child(Self::build_compact_btn("+ Add Sample Hook", false, {
                        let v_add = view.clone();
                        move |_, _, cx| {
                            v_add.update(cx, |this, cx| {
                                this.add_sample_custom_hook(cx);
                            });
                        }
                    })),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Middle-click on folder, breadcrumb, or sidebar item",
                Some("Action performed when middle-clicking a folder with the mouse wheel button"),
                div()
                    .flex()
                    .flex_row()
                    .gap(px(4.0))
                    .flex_wrap()
                    .children(
                        [
                            ("new_tab", "Open in New Tab"),
                            ("new_pane", "Open in Split Pane"),
                            ("new_window", "Open in New Window"),
                            ("none", "Disabled"),
                        ]
                        .into_iter()
                        .map(|(val, lbl)| {
                            let v = view.clone();
                            let s_val = val.to_string();
                            let active = config.actions.middle_click_folder_action == val;
                            Self::build_compact_btn(lbl, active, move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.set_string_setting(
                                        "middle_click_folder_action",
                                        s_val.clone(),
                                        cx,
                                    );
                                });
                            })
                        }),
                    ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Middle-click on tab in Tab Bar",
                Some("Action performed when middle-clicking a tab in the top tab strip"),
                div()
                    .flex()
                    .flex_row()
                    .gap(px(4.0))
                    .flex_wrap()
                    .children(
                        [
                            ("close_tab", "Close Tab"),
                            ("duplicate_tab", "Duplicate Tab"),
                            ("pin_tab", "Pin / Unpin Tab"),
                            ("none", "Disabled"),
                        ]
                        .into_iter()
                        .map(|(val, lbl)| {
                            let v = view.clone();
                            let s_val = val.to_string();
                            let active = config.actions.middle_click_tab_action == val;
                            Self::build_compact_btn(lbl, active, move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.set_string_setting(
                                        "middle_click_tab_action",
                                        s_val.clone(),
                                        cx,
                                    );
                                });
                            })
                        }),
                    ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Ctrl + Left-Click on folder",
                Some("Choose whether Ctrl+Click toggles multi-selection or opens the folder in a new tab"),
                div()
                    .flex()
                    .flex_row()
                    .gap(px(4.0))
                    .children(
                        [
                            ("select", "Toggle Selection"),
                            ("new_tab", "Open in New Tab"),
                        ]
                        .into_iter()
                        .map(|(val, lbl)| {
                            let v = view.clone();
                            let s_val = val.to_string();
                            let active = config.actions.ctrl_click_folder_action == val;
                            Self::build_compact_btn(lbl, active, move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.set_string_setting(
                                        "ctrl_click_folder_action",
                                        s_val.clone(),
                                        cx,
                                    );
                                });
                            })
                        }),
                    ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Double-click on empty background space",
                Some("Action triggered when double-clicking blank space in any file view"),
                div()
                    .flex()
                    .flex_row()
                    .gap(px(4.0))
                    .flex_wrap()
                    .children(
                        [
                            ("navigate_up", "Navigate Up One Level"),
                            ("select_all", "Select All Items"),
                            ("new_folder", "Create New Folder"),
                            ("none", "Disabled"),
                        ]
                        .into_iter()
                        .map(|(val, lbl)| {
                            let v = view.clone();
                            let s_val = val.to_string();
                            let active = config.actions.double_click_empty_action == val;
                            Self::build_compact_btn(lbl, active, move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.set_string_setting(
                                        "double_click_empty_action",
                                        s_val.clone(),
                                        cx,
                                    );
                                });
                            })
                        }),
                    ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Mouse 4 (Back thumb button / XButton1)",
                Some("Action performed when pressing the Mouse 4 side button"),
                div()
                    .flex()
                    .flex_row()
                    .gap(px(4.0))
                    .flex_wrap()
                    .children(
                        [
                            ("navigate_back", "Navigate Back"),
                            ("navigate_up", "Navigate Up"),
                            ("previous_tab", "Previous Tab"),
                            ("none", "Disabled"),
                        ]
                        .into_iter()
                        .map(|(val, lbl)| {
                            let v = view.clone();
                            let s_val = val.to_string();
                            let active = config.actions.mouse4_action == val;
                            Self::build_compact_btn(lbl, active, move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.set_string_setting("mouse4_action", s_val.clone(), cx);
                                });
                            })
                        }),
                    ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Mouse 5 (Forward thumb button / XButton2)",
                Some("Action performed when pressing the Mouse 5 side button"),
                div()
                    .flex()
                    .flex_row()
                    .gap(px(4.0))
                    .flex_wrap()
                    .children(
                        [
                            ("navigate_forward", "Navigate Forward"),
                            ("next_tab", "Next Tab"),
                            ("none", "Disabled"),
                        ]
                        .into_iter()
                        .map(|(val, lbl)| {
                            let v = view.clone();
                            let s_val = val.to_string();
                            let active = config.actions.mouse5_action == val;
                            Self::build_compact_btn(lbl, active, move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.set_string_setting("mouse5_action", s_val.clone(), cx);
                                });
                            })
                        }),
                    ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Ctrl + Mouse Wheel",
                Some("Action performed when scrolling the mouse wheel while holding Ctrl"),
                div()
                    .flex()
                    .flex_row()
                    .gap(px(4.0))
                    .flex_wrap()
                    .children(
                        [
                            ("zoom", "Zoom View / Icon Size"),
                            ("cycle_view", "Cycle Layout Modes"),
                            ("none", "Disabled"),
                        ]
                        .into_iter()
                        .map(|(val, lbl)| {
                            let v = view.clone();
                            let s_val = val.to_string();
                            let active = config.actions.ctrl_wheel_action == val;
                            Self::build_compact_btn(lbl, active, move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.set_string_setting(
                                        "ctrl_wheel_action",
                                        s_val.clone(),
                                        cx,
                                    );
                                });
                            })
                        }),
                    ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Shift + Mouse Wheel",
                Some("Action performed when scrolling the mouse wheel while holding Shift"),
                div()
                    .flex()
                    .flex_row()
                    .gap(px(4.0))
                    .flex_wrap()
                    .children(
                        [
                            ("scroll_horizontal", "Scroll Horizontally"),
                            ("switch_tabs", "Switch Tabs"),
                            ("none", "Disabled"),
                        ]
                        .into_iter()
                        .map(|(val, lbl)| {
                            let v = view.clone();
                            let s_val = val.to_string();
                            let active = config.actions.shift_wheel_action == val;
                            Self::build_compact_btn(lbl, active, move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.set_string_setting(
                                        "shift_wheel_action",
                                        s_val.clone(),
                                        cx,
                                    );
                                });
                            })
                        }),
                    ),
            )
            .into_any_element(),
        ];

        // 2. Commands (Keyboard & Mouse Shortcuts) Expander Header Buttons
        let v_add_cmd = view.clone();
        let v_restore_prompt = view.clone();
        let commands_header_ctrl = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .child(Self::build_compact_btn(
                "\u{E710} Add command",
                true,
                move |_, _, cx| {
                    v_add_cmd.update(cx, |this, cx| {
                        this.open_keybinding_recorder(ActionKind::NewFolder, true, cx);
                    });
                },
            ))
            .child(Self::build_compact_btn(
                "\u{E777} Restore defaults",
                false,
                move |_, _, cx| {
                    v_restore_prompt.update(cx, |this, cx| {
                        this.state.settings_ui.confirming_restore_defaults = true;
                        cx.notify();
                    });
                },
            ));

        let mut command_expander_children: Vec<AnyElement> = Vec::new();

        // Optional Restore Defaults Confirmation TeachingTip Banner
        if data.ui_state.confirming_restore_defaults {
            let v_yes = view.clone();
            let v_no = view.clone();
            command_expander_children.push(
                div()
                    .w_full()
                    .px(px(20.0))
                    .py(px(12.0))
                    .bg(rgba(0xFFB90018u32))
                    .border_t(px(1.0))
                    .border_color(rgba(0xFFB90055u32))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(16.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight(600.0))
                                    .text_color(rgb(0xFFB900))
                                    .child("Restore default keyboard & mouse combinations?"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                                    .child("All customized shortcuts and mouse combinations will be reset to Files-community defaults."),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(8.0))
                            .child(Self::build_compact_btn("Yes, restore defaults", true, move |_, _, cx| {
                                v_yes.update(cx, |this, cx| {
                                    this.reset_all_action_bindings(cx);
                                });
                            }))
                            .child(Self::build_compact_btn("No, cancel", false, move |_, _, cx| {
                                v_no.update(cx, |this, cx| {
                                    this.state.settings_ui.confirming_restore_defaults = false;
                                    cx.notify();
                                });
                            })),
                    )
                    .into_any_element(),
            );
        }

        // Interactive Key & Mouse Binding Editor / Recorder Card (KeyBindingEditorDialog parity)
        if let Some(ref rec) = data.ui_state.recorder {
            command_expander_children.push(
                Self::build_keybinding_recorder_card(rec, &data.all_actions, view.clone())
                    .into_any_element(),
            );
        }

        // Filter Bar (Search Box + Category Filter Pills)
        let is_search_focused = data.ui_state.actions_search_focused;
        let search_q = data.ui_state.actions_search_query.clone();
        let v_clear_search = view.clone();

        let filter_pills = [
            ("all", "All"),
            ("keyboard", "Keyboard"),
            ("mouse", "Mouse"),
            ("customized", "Customized"),
            ("Navigation", "Navigation"),
            ("Files & Editing", "Files & Editing"),
            ("Selection", "Selection"),
            ("Layout & View", "Layout & View"),
            ("Tabs & Windows", "Tabs & Windows"),
            ("Dual Pane", "Dual Pane"),
            ("System & Tools", "System"),
        ];
        let mut filter_row = div().flex().flex_row().gap(px(4.0)).flex_wrap();
        for (f_code, f_label) in filter_pills {
            let v = view.clone();
            let code_str = f_code.to_string();
            let active = data.ui_state.actions_filter == f_code;
            filter_row = filter_row.child(Self::build_compact_btn(
                f_label,
                active,
                move |_, _, cx| {
                    v.update(cx, |this, cx| {
                        this.state.settings_ui.actions_filter = code_str.clone();
                        cx.notify();
                    });
                },
            ));
        }

        command_expander_children.push(
            div()
                .w_full()
                .px(px(16.0))
                .py(px(12.0))
                .bg(rgba(0x00000024u32))
                .border_t(px(1.0))
                .border_color(rgba(UiConstants::CARD_STROKE_RGBA))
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
                                .text_size(px(13.0))
                                .font_weight(FontWeight(600.0))
                                .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                                .child("Keyboard Shortcuts & Mouse Combinations"),
                        )
                        .child(
                            // Interactive Search Box
                            div()
                                .w(px(260.0))
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .child(render_text_input(
                                            "settings-actions-search",
                                            &data.ui_state.actions_search_input,
                                            "Search actions or keys...",
                                            is_search_focused,
                                            false,
                                            TextInputMode::SingleLine,
                                            TextInputStyle::compact_search(),
                                            view.clone(),
                                            Rc::new(|app| {
                                                Some(&mut app.state.settings_ui.actions_search_input)
                                            }),
                                            Some(Rc::new(|app, _win, _cx| {
                                                app.state.settings_ui.actions_search_focused = true;
                                                app.state.settings_ui.search_focused = false;
                                            })),
                                        )),
                                )
                                .children(if !search_q.is_empty() {
                                    vec![div()
                                        .px(px(6.0))
                                        .py(px(6.0))
                                        .rounded(px(4.0))
                                        .bg(rgba(0xFFFFFF10u32))
                                        .text_size(px(10.0))
                                        .font_family(UiConstants::FONT_ICONS)
                                        .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                                        .cursor_pointer()
                                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                            cx.stop_propagation();
                                            v_clear_search.update(cx, |this, cx| {
                                                this.state.settings_ui.clear_actions_search();
                                                cx.notify();
                                            });
                                        })
                                        .child("\u{E711}")
                                        .into_any_element()]
                                } else {
                                    vec![]
                                }),
                        ),
                )
                .child(filter_row)
                .into_any_element(),
        );

        // Filtered Action Rows
        let q_lower = data.ui_state.actions_search_query.trim().to_lowercase();
        let active_filter = data.ui_state.actions_filter.as_str();

        let mut matching_rows: Vec<AnyElement> = Vec::new();
        for (action, combo_opt, is_customized) in &data.all_actions {
            let is_mouse = combo_opt.as_ref().map(|c| c.is_mouse()).unwrap_or(false)
                || matches!(action.category(), ActionCategory::MouseGestures);
            let cat_label = action.category().label();

            let pass_filter = match active_filter {
                "all" => true,
                "keyboard" => !is_mouse,
                "mouse" => is_mouse,
                "customized" => *is_customized,
                other => cat_label == other,
            };
            if !pass_filter {
                continue;
            }

            if !q_lower.is_empty() {
                let combo_str = combo_opt
                    .as_ref()
                    .map(|c| c.to_string().to_lowercase())
                    .unwrap_or_default();
                let pretty_str = combo_opt
                    .as_ref()
                    .map(|c| c.display_tokens().join("+").to_lowercase())
                    .unwrap_or_default();
                if !action.label().to_lowercase().contains(&q_lower)
                    && !action.description().to_lowercase().contains(&q_lower)
                    && !cat_label.to_lowercase().contains(&q_lower)
                    && !combo_str.contains(&q_lower)
                    && !pretty_str.contains(&q_lower)
                {
                    continue;
                }
            }

            let act = *action;
            let is_editing_this = data
                .ui_state
                .recorder
                .as_ref()
                .map(|r| r.action == act && !r.is_add_mode)
                .unwrap_or(false);
            let v_edit = view.clone();
            let v_reset = view.clone();
            let v_unbind = view.clone();
            let v_row_click = view.clone();

            matching_rows.push(
                div()
                    .w_full()
                    .min_h(px(52.0))
                    .px(px(16.0))
                    .py(px(8.0))
                    .border_t(px(1.0))
                    .border_color(rgba(UiConstants::CARD_STROKE_RGBA))
                    .bg(if is_editing_this {
                        rgba(0x0078D422u32)
                    } else {
                        rgba(0x00000014u32)
                    })
                    .hover(|s| s.bg(rgba(0xFFFFFF0Cu32)))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        v_row_click.update(cx, |this, cx| {
                            this.open_keybinding_recorder(act, false, cx);
                        });
                    })
                    .child(
                        // Left: Icon + Title + Description + Category / Customized badges
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(12.0))
                            .flex_1()
                            .min_w(px(0.0))
                            .child(
                                div()
                                    .w(px(28.0))
                                    .h(px(28.0))
                                    .rounded(px(5.0))
                                    .bg(rgba(0xFFFFFF0Cu32))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .flex_shrink_0()
                                    .text_size(px(14.0))
                                    .font_family(UiConstants::FONT_ICONS)
                                    .text_color(if *is_customized {
                                        rgb(0x60CDFF)
                                    } else {
                                        rgba(UiConstants::TEXT_SECONDARY_RGBA)
                                    })
                                    .child(act.icon()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .text_size(px(13.0))
                                                    .font_weight(FontWeight(600.0))
                                                    .text_color(rgba(
                                                        UiConstants::TEXT_PRIMARY_RGBA,
                                                    ))
                                                    .child(act.label()),
                                            )
                                            .child(
                                                div()
                                                    .px(px(6.0))
                                                    .py(px(1.0))
                                                    .rounded(px(3.0))
                                                    .bg(rgba(0xFFFFFF0Eu32))
                                                    .text_size(px(10.0))
                                                    .text_color(rgba(
                                                        UiConstants::TEXT_SECONDARY_RGBA,
                                                    ))
                                                    .child(cat_label),
                                            )
                                            .children(if *is_customized {
                                                vec![div()
                                                    .px(px(6.0))
                                                    .py(px(1.0))
                                                    .rounded(px(3.0))
                                                    .bg(rgba(0x0078D433u32))
                                                    .border(px(1.0))
                                                    .border_color(rgba(0x60CDFF55u32))
                                                    .text_size(px(10.0))
                                                    .font_weight(FontWeight(600.0))
                                                    .text_color(rgb(0x60CDFF))
                                                    .child("Customized")
                                                    .into_any_element()]
                                            } else {
                                                vec![]
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                                            .child(act.description()),
                                    ),
                            ),
                    )
                    .child(
                        // Middle: WinUI 3 Keycap pills
                        div()
                            .flex_shrink_0()
                            .child(Self::render_keybinding_pills(combo_opt.as_ref())),
                    )
                    .child(
                        // Right: Edit, Reset, Delete buttons (ActionsPage.xaml RowActions parity)
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(4.0))
                            .flex_shrink_0()
                            .child(
                                div()
                                    .w(px(30.0))
                                    .h(px(28.0))
                                    .rounded(px(4.0))
                                    .bg(rgba(0xFFFFFF0Cu32))
                                    .border(px(1.0))
                                    .border_color(rgba(UiConstants::STROKE_RGBA))
                                    .hover(|s| s.bg(rgba(0xFFFFFF22u32)))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        cx.stop_propagation();
                                        v_edit.update(cx, |this, cx| {
                                            this.open_keybinding_recorder(act, false, cx);
                                        });
                                    })
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .font_family(UiConstants::FONT_ICONS)
                                            .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                                            .child("\u{E70F}"), // Edit
                                    ),
                            )
                            .children(if *is_customized {
                                vec![div()
                                    .w(px(30.0))
                                    .h(px(28.0))
                                    .rounded(px(4.0))
                                    .bg(rgba(0xFFFFFF0Cu32))
                                    .border(px(1.0))
                                    .border_color(rgba(UiConstants::STROKE_RGBA))
                                    .hover(|s| s.bg(rgba(0xFFFFFF22u32)))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        cx.stop_propagation();
                                        v_reset.update(cx, |this, cx| {
                                            this.reset_single_action_binding(act, cx);
                                        });
                                    })
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .font_family(UiConstants::FONT_ICONS)
                                            .text_color(rgb(0x60CDFF))
                                            .child("\u{E777}"), // Reset to default
                                    )
                                    .into_any_element()]
                            } else {
                                vec![]
                            })
                            .child(
                                div()
                                    .w(px(30.0))
                                    .h(px(28.0))
                                    .rounded(px(4.0))
                                    .bg(rgba(0xFFFFFF0Cu32))
                                    .border(px(1.0))
                                    .border_color(rgba(UiConstants::STROKE_RGBA))
                                    .hover(|s| s.bg(rgba(0xE8112344u32)))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        cx.stop_propagation();
                                        v_unbind.update(cx, |this, cx| {
                                            this.unbind_action(act, cx);
                                        });
                                    })
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .font_family(UiConstants::FONT_ICONS)
                                            .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                                            .child("\u{E74D}"), // Delete / Unbind
                                    ),
                            ),
                    )
                    .into_any_element(),
            );
        }

        command_expander_children.extend(matching_rows);

        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(Self::settings_expander(
                "actions_mouse",
                data.ui_state.is_expanded("actions_mouse"),
                "\u{E962}",
                "Mouse Combinations & Click Gestures",
                Some("Configure Middle-Click, Ctrl+Click, Double-Click, Mouse 4/5, and Mouse Wheel actions"),
                None,
                mouse_items,
                view.clone(),
            ))
            .child(Self::settings_expander(
                "actions_commands",
                data.ui_state.is_expanded("actions_commands"),
                "\u{E765}",
                "Commands (Keyboard & Mouse Shortcuts)",
                Some("Click any command or press Edit to record a new keyboard shortcut or mouse combination"),
                Some(commands_header_ctrl.into_any_element()),
                command_expander_children,
                view,
            ))
    }

    /// Interactive Key & Mouse Combination Recorder Card (`KeyBindingEditorDialog.xaml` parity).
    pub(super) fn build_keybinding_recorder_card(
        rec: &KeyBindingRecorderState,
        all_actions: &[(ActionKind, Option<KeyCombination>, bool)],
        view: Entity<crate::app::AppWindow>,
    ) -> Div {
        let act = rec.action;
        let v_save = view.clone();
        let v_cancel = view.clone();
        let v_reset = view.clone();
        let v_mouse_mid = view.clone();
        let v_mouse_m4 = view.clone();
        let v_mouse_m5 = view.clone();
        let v_mouse_dbl = view.clone();
        let v_mouse_wheel = view.clone();

        // Preset chips for quick mouse / special combination assignment
        let quick_combos: &[(&str, KeyCombination)] = &[
            ("Mouse 4 (Back)", KeyCombination::mouse("Mouse4")),
            ("Mouse 5 (Forward)", KeyCombination::mouse("Mouse5")),
            ("Middle Click", KeyCombination::mouse("MiddleClick")),
            ("Middle Click Tab", KeyCombination::mouse("MiddleClickTab")),
            ("Double-Click Blank", KeyCombination::mouse("DoubleClickBlank")),
            ("Ctrl + Wheel Up", KeyCombination::mouse("WheelUp").with_ctrl()),
            ("Ctrl + Wheel Down", KeyCombination::mouse("WheelDown").with_ctrl()),
            ("Ctrl + Shift + N", KeyCombination::new("n").with_ctrl_shift()),
            ("Alt + Enter", KeyCombination::new("enter").with_alt()),
            ("Ctrl + Enter", KeyCombination::new("enter").with_ctrl()),
        ];

        let mut preset_row = div().flex().flex_row().items_center().gap(px(4.0)).flex_wrap();
        for (lbl, combo) in quick_combos {
            let v = view.clone();
            let c_clone = combo.clone();
            let is_cur = rec.recorded_combo.as_ref().map(|r| r.matches(&c_clone)).unwrap_or(false);
            preset_row = preset_row.child(Self::build_compact_btn(
                lbl.to_string(),
                is_cur,
                move |_, _, cx| {
                    let cc = c_clone.clone();
                    v.update(cx, |this, cx| {
                        this.record_candidate_binding(cc, cx);
                    });
                },
            ));
        }

        // Action selector pills when in Add Command mode
        let mut action_selector = div();
        if rec.is_add_mode {
            let mut pills = div().flex().flex_row().gap(px(4.0)).flex_wrap().max_h(px(110.0)).id("tag-pills-scroll").overflow_y_scroll();
            for (candidate, _, _) in all_actions.iter().take(24) {
                let c_act = *candidate;
                let v = view.clone();
                pills = pills.child(Self::build_compact_btn(
                    c_act.label(),
                    c_act == act,
                    move |_, _, cx| {
                        v.update(cx, |this, cx| {
                            this.open_keybinding_recorder(c_act, true, cx);
                        });
                    },
                ));
            }
            action_selector = div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                        .child("Choose an action:"),
                )
                .child(pills);
        }

        div()
            .w_full()
            .p(px(16.0))
            .bg(rgba(0x0078D418u32))
            .border_t(px(1.5))
            .border_b(px(1.5))
            .border_color(rgb(0x0078D4))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .font_weight(FontWeight(600.0))
                                    .text_color(rgb(0x60CDFF))
                                    .child(if rec.is_add_mode {
                                        format!("Add Shortcut / Mouse Combination — {}", act.label())
                                    } else {
                                        format!("Edit Shortcut / Mouse Combination — {}", act.label())
                                    }),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                                    .child(act.description()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(6.0))
                            .child(Self::build_compact_btn(
                                "Save",
                                true,
                                move |_, _, cx| {
                                    v_save.update(cx, |this, cx| {
                                        this.commit_keybinding_recorder(cx);
                                    });
                                },
                            ))
                            .child(Self::build_compact_btn(
                                "Reset Default",
                                false,
                                move |_, _, cx| {
                                    v_reset.update(cx, |this, cx| {
                                        this.reset_single_action_binding(act, cx);
                                        this.state.settings_ui.recorder = None;
                                        cx.notify();
                                    });
                                },
                            ))
                            .child(Self::build_compact_btn(
                                "Cancel (Esc)",
                                false,
                                move |_, _, cx| {
                                    v_cancel.update(cx, |this, cx| {
                                        this.state.settings_ui.recorder = None;
                                        cx.notify();
                                    });
                                },
                            )),
                    ),
            )
            .children(if rec.is_add_mode {
                vec![action_selector.into_any_element()]
            } else {
                vec![]
            })
            .child(
                // Live Keyboard & Mouse Capture Box
                div()
                    .id("keybinding-recorder-capture-box")
                    .w_full()
                    .min_h(px(56.0))
                    .px(px(16.0))
                    .py(px(10.0))
                    .rounded(px(6.0))
                    .bg(rgba(0x00000048u32))
                    .border(px(1.5))
                    .border_color(rgb(0x60CDFF))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    // Capture Middle-Click inside recorder box
                    .on_mouse_down(MouseButton::Middle, move |ev, _, cx| {
                        cx.stop_propagation();
                        let combo = KeyCombination {
                            key: "MiddleClick".to_string(),
                            ctrl: ev.modifiers.control,
                            alt: ev.modifiers.alt,
                            shift: ev.modifiers.shift,
                        };
                        v_mouse_mid.update(cx, |this, cx| {
                            this.record_candidate_binding(combo, cx);
                        });
                    })
                    // Capture Mouse 4 (Back) inside recorder box
                    .on_mouse_down(
                        MouseButton::Navigate(NavigationDirection::Back),
                        move |ev, _, cx| {
                            cx.stop_propagation();
                            let combo = KeyCombination {
                                key: "Mouse4".to_string(),
                                ctrl: ev.modifiers.control,
                                alt: ev.modifiers.alt,
                                shift: ev.modifiers.shift,
                            };
                            v_mouse_m4.update(cx, |this, cx| {
                                this.record_candidate_binding(combo, cx);
                            });
                        },
                    )
                    // Capture Mouse 5 (Forward) inside recorder box
                    .on_mouse_down(
                        MouseButton::Navigate(NavigationDirection::Forward),
                        move |ev, _, cx| {
                            cx.stop_propagation();
                            let combo = KeyCombination {
                                key: "Mouse5".to_string(),
                                ctrl: ev.modifiers.control,
                                alt: ev.modifiers.alt,
                                shift: ev.modifiers.shift,
                            };
                            v_mouse_m5.update(cx, |this, cx| {
                                this.record_candidate_binding(combo, cx);
                            });
                        },
                    )
                    // Capture Double-Click or modifier+LeftClick inside recorder box
                    .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
                        cx.stop_propagation();
                        if ev.click_count >= 2
                            || ev.modifiers.control
                            || ev.modifiers.alt
                            || ev.modifiers.shift
                        {
                            let key = if ev.click_count >= 2 {
                                "DoubleClick"
                            } else {
                                "LeftClick"
                            };
                            let combo = KeyCombination {
                                key: key.to_string(),
                                ctrl: ev.modifiers.control,
                                alt: ev.modifiers.alt,
                                shift: ev.modifiers.shift,
                            };
                            v_mouse_dbl.update(cx, |this, cx| {
                                this.record_candidate_binding(combo, cx);
                            });
                        }
                    })
                    // Capture Mouse Wheel (e.g. Ctrl+WheelUp / Ctrl+WheelDown) inside recorder box
                    .on_scroll(move |ev, _, cx| {
                        cx.stop_propagation();
                        let dy: f32 = ev.delta.pixel_delta(px(16.0)).y.into();
                        if dy.abs() > 0.1 {
                            let key = if dy > 0.0 { "WheelUp" } else { "WheelDown" };
                            let combo = KeyCombination {
                                key: key.to_string(),
                                ctrl: ev.modifiers.control,
                                alt: ev.modifiers.alt,
                                shift: ev.modifiers.shift,
                            };
                            v_mouse_wheel.update(cx, |this, cx| {
                                this.record_candidate_binding(combo, cx);
                            });
                        }
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight(600.0))
                                    .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                                    .child(
                                        "Listening for input: press any keyboard shortcut or click/scroll here with your mouse",
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                                    .child(
                                        "Supports Ctrl/Alt/Shift + Key, F1–F12, Middle-Click, Mouse 4/5, Double-Click, or Ctrl + Mouse Wheel",
                                    ),
                            ),
                    )
                    .child(Self::render_keybinding_pills(rec.recorded_combo.as_ref())),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                            .child("Or click a Mouse / Shortcut preset chip:"),
                    )
                    .child(preset_row),
            )
            .children(if let Some(conflict) = rec.conflict_action {
                vec![div()
                    .w_full()
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded(px(5.0))
                    .bg(rgba(0xFFB90020u32))
                    .border(px(1.0))
                    .border_color(rgba(0xFFB90066u32))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_family(UiConstants::FONT_ICONS)
                            .text_color(rgb(0xFFB900))
                            .child("\u{E7BA}"),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                            .child(format!(
                                "This combination is currently assigned to \"{}\". Clicking Save will reassign it to \"{}\".",
                                conflict.label(),
                                act.label()
                            )),
                    )
                    .into_any_element()]
            } else {
                vec![]
            })
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 6. FILE TAGS PAGE (Files-community TagsPage.xaml parity)
    // ─────────────────────────────────────────────────────────────────────────

}
