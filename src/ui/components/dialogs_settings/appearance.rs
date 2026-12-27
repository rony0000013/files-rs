use super::*;

impl crate::ui::components::dialogs::DialogsView {
    pub(super) fn build_appearance_settings(
        config: &crate::config::config::AppConfig,
        data: &SettingsPreReadData,
        view: Entity<crate::app::AppWindow>,
    ) -> Div {
        let themes = [
            ("system", "Default (System)"),
            ("dark", "Dark"),
            ("light", "Light"),
            ("high_contrast", "High Contrast"),
        ];
        let mut theme_pills = div().flex().flex_row().gap(px(4.0)).flex_wrap();
        for (code, label) in themes {
            let v = view.clone();
            let c_str = code.to_string();
            let is_sel = config.appearance.theme == code;
            theme_pills = theme_pills.child(Self::build_compact_btn(
                label,
                is_sel,
                move |_, win, cx| {
                    v.update(cx, |this, cx| {
                        this.set_theme(c_str.clone(), cx);
                    });
                    Self::apply_chrome_live("mica_enabled", win, &v, cx);
                },
            ));
        }

        let backdrops = [
            ("mica_alt", "Mica Alt"),
            ("mica", "Mica"),
            ("acrylic", "Acrylic"),
            ("solid", "None (Solid)"),
        ];
        let mut backdrop_pills = div().flex().flex_row().gap(px(4.0)).flex_wrap();
        for (code, label) in backdrops {
            let v = view.clone();
            let c_str = code.to_string();
            let is_sel = config.appearance.backdrop_material == code;
            backdrop_pills = backdrop_pills.child(Self::build_compact_btn(
                label,
                is_sel,
                move |_, win, cx| {
                    v.update(cx, |this, cx| {
                        this.set_backdrop_material(c_str.clone(), cx);
                    });
                    Self::apply_chrome_live("mica_enabled", win, &v, cx);
                },
            ));
        }

        // Visual mini-window theme preset cards (Files-community AppThemeResourcesItemTemplate parity)
        let custom_bg = config
            .appearance
            .custom_surface_hex
            .as_deref()
            .and_then(crate::ui::constants::ThemePalette::parse_hex_rgb)
            .unwrap_or(0x1F1F1F);
        let custom_accent = config
            .appearance
            .custom_accent_hex
            .as_deref()
            .and_then(crate::ui::constants::ThemePalette::parse_hex_rgb)
            .unwrap_or(0x0078D4);
        let presets: &[(&str, u32, u32)] = &[
            ("Default", 0x1F1F1F, 0x0078D4),
            ("Fluent 11", 0x191919, 0x60CDFF),
            ("Mica Alt", 0x16181D, 0x60CDFF),
            ("OLED Pure Black", 0x000000, 0x4CC2FF),
            ("Nord", 0x2E3440, 0x88C0D0),
            ("Catppuccin Mocha", 0x1E1E2E, 0xCBA6F7),
            ("Tokyo Night", 0x1A1B26, 0x7AA2F7),
            ("Solarized", 0x002B36, 0x268BD2),
            ("Aero Glass", 0xE8F1FA, 0x0078D4),
            ("Cool Blue", 0x132235, 0x3B9EFF),
            ("Emerald", 0x132A22, 0x10B981),
            ("Amethyst", 0x241734, 0xA855F7),
            ("Sunset Gold", 0x2B2114, 0xF59E0B),
            ("Crimson", 0x2D161B, 0xEF4444),
            ("Slate", 0x1E242B, 0x64748B),
            ("Custom", custom_bg, custom_accent),
        ];
        let mut preset_grid = div()
            .w_full()
            .p(px(12.0))
            .bg(rgba(0x00000018u32))
            .border_t(px(1.0))
            .border_color(rgba(UiConstants::CARD_STROKE_RGBA))
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(10.0));

        let mut all_presets: Vec<(String, u32, u32)> = presets
            .iter()
            .map(|&(name, bg, acc)| (name.to_string(), bg, acc))
            .collect();
        {
            static USER_THEMES_CACHE: std::sync::OnceLock<
                parking_lot::Mutex<Option<(std::time::Instant, Vec<(String, u32, u32)>)>>,
            > = std::sync::OnceLock::new();
            let cache = USER_THEMES_CACHE.get_or_init(|| parking_lot::Mutex::new(None));
            let user_entries: Vec<(String, u32, u32)> = {
                let mut guard = cache.lock();
                let fresh = guard
                    .as_ref()
                    .is_some_and(|(t, _)| t.elapsed() < std::time::Duration::from_secs(5));
                if fresh {
                    guard.as_ref().map(|(_, v)| v.clone()).unwrap_or_default()
                } else {
                    let mut loaded = Vec::new();
                    if let Some(themes_dir) = crate::config::config::AppConfig::config_path()
                        .parent()
                        .map(|p| p.join("themes"))
                    {
                        for pack in files_core::theme_pack::load_user_theme_packs(&themes_dir) {
                            let bg = crate::ui::constants::ThemePalette::parse_hex_rgb(
                                &pack.bg_main_hex,
                            )
                            .unwrap_or(0x1F1F1F);
                            let acc = crate::ui::constants::ThemePalette::parse_hex_rgb(
                                &pack.accent_hex,
                            )
                            .unwrap_or(0x0078D4);
                            loaded.push((pack.name, bg, acc));
                        }
                    }
                    *guard = Some((std::time::Instant::now(), loaded.clone()));
                    loaded
                }
            };
            for (name, bg, acc) in user_entries {
                if !all_presets
                    .iter()
                    .any(|(existing, _, _)| existing.eq_ignore_ascii_case(&name))
                {
                    all_presets.push((name, bg, acc));
                }
            }
        }

        for (name, bg_hex, accent_hex) in all_presets {
            let is_sel = config.appearance.theme_preset == name;
            let v = view.clone();
            let n_str = name.clone();
            preset_grid = preset_grid.child(
                div()
                    .w(px(116.0))
                    .rounded(px(6.0))
                    .border(px(if is_sel { 2.0 } else { 1.0 }))
                    .border_color(if is_sel {
                        rgb(accent_hex)
                    } else {
                        rgba(UiConstants::STROKE_RGBA)
                    })
                    .overflow_hidden()
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, move |_, win, cx| {
                        v.update(cx, |this, cx| {
                            this.set_string_setting("theme_preset", n_str.clone(), cx);
                        });
                        Self::apply_chrome_live("mica_enabled", win, &v, cx);
                    })
                    .child(
                        // Mini Unibody Window Preview
                        div()
                            .h(px(58.0))
                            .w_full()
                            .bg(rgb(bg_hex))
                            .flex()
                            .flex_col()
                            .child(
                                // Mini tab strip
                                div()
                                    .h(px(14.0))
                                    .px(px(6.0))
                                    .pt(px(3.0))
                                    .flex()
                                    .items_end()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .w(px(34.0))
                                            .h(px(11.0))
                                            .bg(rgba(0xFFFFFF1Eu32))
                                            .rounded_t(px(3.0))
                                            .border_b(px(2.0))
                                            .border_color(rgb(accent_hex)),
                                    )
                                    .child(
                                        div()
                                            .w(px(24.0))
                                            .h(px(9.0))
                                            .bg(rgba(0xFFFFFF0Au32))
                                            .rounded_t(px(3.0)),
                                    ),
                            )
                            .child(
                                // Mini content area
                                div()
                                    .flex_1()
                                    .m(px(4.0))
                                    .rounded(px(4.0))
                                    .bg(rgba(0xFFFFFF10u32))
                                    .border(px(1.0))
                                    .border_color(rgba(0xFFFFFF14u32)),
                            ),
                    )
                    .child(
                        div()
                            .py(px(5.0))
                            .px(px(6.0))
                            .bg(rgba(0xFFFFFF08u32))
                            .text_size(px(11.5))
                            .text_center()
                            .font_weight(if is_sel {
                                FontWeight(600.0)
                            } else {
                                FontWeight(400.0)
                            })
                            .text_color(if is_sel {
                                rgb(0xFFFFFF)
                            } else {
                                rgba(UiConstants::TEXT_SECONDARY_RGBA)
                            })
                            .child(name),
                    ),
            );
        }

        let tint_pct = (config.appearance.mica_tint_strength.clamp(0.0, 1.0) * 100.0).round() as i32;
        let v_tint_dec = view.clone();
        let v_tint_inc = view.clone();
        let tint_slider_ctrl = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .child(Self::build_compact_btn("−", false, move |_, _, cx| {
                v_tint_dec.update(cx, |this, cx| {
                    let cur = this.state.settings.read(cx).config().appearance.mica_tint_strength;
                    this.set_mica_tint_strength((cur - 0.05).max(0.0), cx);
                });
            }))
            .child(
                div()
                    .w(px(140.0))
                    .h(px(6.0))
                    .rounded(px(3.0))
                    .bg(rgba(0xFFFFFF22u32))
                    .overflow_hidden()
                    .child(
                        div()
                            .h_full()
                            .w(px(140.0 * config.appearance.mica_tint_strength.clamp(0.0, 1.0)))
                            .rounded(px(3.0))
                            .bg(rgb(crate::ui::constants::ThemePalette::current().accent_rgb)),
                    ),
            )
            .child(Self::build_compact_btn("+", false, move |_, _, cx| {
                v_tint_inc.update(cx, |this, cx| {
                    let cur = this.state.settings.read(cx).config().appearance.mica_tint_strength;
                    this.set_mica_tint_strength((cur + 0.05).min(1.0), cx);
                });
            }))
            .child(
                div()
                    .min_w(px(38.0))
                    .text_right()
                    .text_size(px(12.0))
                    .font_weight(FontWeight(600.0))
                    .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                    .child(format!("{}%", tint_pct)),
            );

        let color_swatch_row = |slot: &'static str,
                                current_hex: Option<&str>,
                                swatches: &[(&str, u32)],
                                v: Entity<crate::app::AppWindow>| {
            let mut row = div().flex().flex_row().items_center().gap(px(6.0)).flex_wrap();
            for &(hex_str, rgb_val) in swatches {
                let is_sel = current_hex
                    .is_some_and(|c| c.eq_ignore_ascii_case(hex_str));
                let v_c = v.clone();
                let h_owned = hex_str.to_string();
                row = row.child(
                    div()
                        .w(px(20.0))
                        .h(px(20.0))
                        .rounded(px(10.0))
                        .bg(rgb(rgb_val))
                        .border(px(if is_sel { 2.0 } else { 1.0 }))
                        .border_color(if is_sel {
                            rgb(0xFFFFFF)
                        } else {
                            rgba(0xFFFFFF44u32)
                        })
                        .cursor_pointer()
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            v_c.update(cx, |this, cx| {
                                this.set_custom_theme_color(slot, Some(h_owned.clone()), cx);
                            });
                        }),
                );
            }
            let v_reset = v;
            row.child(Self::build_compact_btn(
                "Reset",
                current_hex.is_none(),
                move |_, _, cx| {
                    v_reset.update(cx, |this, cx| {
                        this.set_custom_theme_color(slot, None, cx);
                    });
                },
            ))
        };

        let accent_swatches: &[(&str, u32)] = &[
            ("#0078D4", 0x0078D4),
            ("#3B9EFF", 0x3B9EFF),
            ("#10B981", 0x10B981),
            ("#A855F7", 0xA855F7),
            ("#EC4899", 0xEC4899),
            ("#EF4444", 0xEF4444),
            ("#F59E0B", 0xF59E0B),
            ("#14B8A6", 0x14B8A6),
            ("#64748B", 0x64748B),
        ];
        let surface_swatches: &[(&str, u32)] = &[
            ("#191919", 0x191919),
            ("#0F172A", 0x0F172A),
            ("#132235", 0x132235),
            ("#132A22", 0x132A22),
            ("#241734", 0x241734),
            ("#2B2114", 0x2B2114),
            ("#2D161B", 0x2D161B),
            ("#1E242B", 0x1E242B),
        ];
        let border_steps: &[(&str, f32)] = &[
            ("Subtle", 0.04),
            ("Default", 0.06),
            ("Medium", 0.12),
            ("Crisp", 0.18),
        ];
        let mut border_pills = div().flex().flex_row().gap(px(4.0));
        for &(lbl, val) in border_steps {
            let is_sel = (config.appearance.card_border_opacity - val).abs() < 0.015;
            let v_b = view.clone();
            border_pills = border_pills.child(Self::build_compact_btn(lbl, is_sel, move |_, _, cx| {
                v_b.update(cx, |this, cx| {
                    this.set_card_border_opacity(val, cx);
                });
            }));
        }

        let mut theme_color_items: Vec<AnyElement> = vec![preset_grid.into_any_element()];
        {
            let v_exp = view.clone();
            let v_rst = view.clone();
            theme_color_items.push(
                Self::settings_expander_row(
                    "Theme Packs (theme.toml)",
                    Some("Export your active palette to themes/*.toml or reset to the OS system theme"),
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(6.0))
                        .child(Self::build_compact_btn("Export theme.toml", false, move |_, _, cx| {
                            v_exp.update(cx, |this, cx| {
                                this.export_current_theme_toml(cx);
                            });
                        }))
                        .child(Self::build_compact_btn("Reset to System", false, move |_, _, cx| {
                            v_rst.update(cx, |this, cx| {
                                this.reset_theme_to_default(cx);
                            });
                        })),
                )
                .into_any_element(),
            );
        }
        if config.appearance.backdrop_material != "solid" {
            theme_color_items.push(
                Self::settings_expander_row(
                    "Backdrop tint opacity",
                    Some("Adjust how strongly the tint covers the blurred desktop wallpaper"),
                    tint_slider_ctrl,
                )
                .into_any_element(),
            );
        }
        theme_color_items.push(
            Self::settings_expander_row(
                "Custom accent color",
                Some("Override the highlight color used for tabs, toggles, and selections"),
                color_swatch_row(
                    "accent",
                    config.appearance.custom_accent_hex.as_deref(),
                    accent_swatches,
                    view.clone(),
                ),
            )
            .into_any_element(),
        );
        theme_color_items.push(
            Self::settings_expander_row(
                "Custom window surface",
                Some("Override the base window background tint"),
                color_swatch_row(
                    "surface",
                    config.appearance.custom_surface_hex.as_deref(),
                    surface_swatches,
                    view.clone(),
                ),
            )
            .into_any_element(),
        );
        theme_color_items.push(
            Self::settings_expander_row(
                "Custom sidebar tint",
                Some("Override the left navigation sidebar background tint"),
                color_swatch_row(
                    "sidebar",
                    config.appearance.custom_sidebar_hex.as_deref(),
                    surface_swatches,
                    view.clone(),
                ),
            )
            .into_any_element(),
        );
        theme_color_items.push(
            Self::settings_expander_row(
                "Card border contrast",
                Some("Control the 1px stroke visibility around cards and panes"),
                border_pills,
            )
            .into_any_element(),
        );

        // Installed System Fonts (quick presets + full scrollable system font list)
        let quick_fonts = [
            "Segoe UI Variable Text",
            "Segoe UI",
            "Cascadia Code",
            "Inter",
            "Consolas",
        ];
        let mut all_fonts: Vec<String> = quick_fonts.iter().map(|s| (*s).to_string()).collect();
        for sys_font in &data.installed_fonts {
            if !all_fonts.iter().any(|f| f.eq_ignore_ascii_case(sys_font)) {
                all_fonts.push(sys_font.clone());
            }
        }
        let mut font_pills = div()
            .id("appearance-font-list")
            .flex()
            .flex_row()
            .gap(px(4.0))
            .flex_wrap()
            .max_w(px(520.0))
            .max_h(px(136.0))
            .overflow_y_scroll();
        for f in all_fonts {
            let v = view.clone();
            let is_sel = config.appearance.font_family == f;
            let f_label = f.clone();
            let f_click = f;
            font_pills = font_pills.child(Self::build_compact_btn(
                &f_label,
                is_sel,
                move |_, _, cx| {
                    v.update(cx, |this, cx| {
                        let se = this.state.settings.clone();
                        let eid = se.entity_id();
                        se.update(cx, |s, cx| {
                            s.set_font_family(f_click.clone(), cx, eid);
                        });
                        cx.notify();
                    });
                },
            ));
        }

        let cur_size = config.appearance.font_size;
        let v_dec = view.clone();
        let v_inc = view.clone();
        let font_size_ctrl = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .child(Self::build_compact_btn("−", false, move |_, _, cx| {
                v_dec.update(cx, |this, cx| {
                    let se = this.state.settings.clone();
                    let eid = se.entity_id();
                    let next = (se.read(cx).config().appearance.font_size - 1.0).max(10.0);
                    se.update(cx, |s, cx| s.set_font_size(next, cx, eid));
                    cx.notify();
                });
            }))
            .child(
                div()
                    .min_w(px(48.0))
                    .text_center()
                    .text_size(px(13.0))
                    .font_weight(FontWeight(600.0))
                    .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                    .child(format!("{:.0} px", cur_size)),
            )
            .child(Self::build_compact_btn("+", false, move |_, _, cx| {
                v_inc.update(cx, |this, cx| {
                    let se = this.state.settings.clone();
                    let eid = se.entity_id();
                    let next = (se.read(cx).config().appearance.font_size + 1.0).min(20.0);
                    se.update(cx, |s, cx| s.set_font_size(next, cx, eid));
                    cx.notify();
                });
            }));

        // Address bar expander
        let address_bar_items: Vec<AnyElement> = vec![
            Self::settings_expander_row(
                "Show Shelf pane toggle button",
                Some("Display the file staging Shelf toggle button in the chrome"),
                Self::settings_toggle_switch(
                    config.appearance.show_shelf_button,
                    "show_shelf_button",
                    view.clone(),
                ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Show Status Center button",
                Some("Control when the ongoing operations & notifications button is visible"),
                div()
                    .flex()
                    .flex_row()
                    .gap(px(4.0))
                    .child(Self::build_compact_btn(
                        "Always",
                        config.appearance.status_center_visibility == "always",
                        {
                            let v = view.clone();
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.set_string_setting(
                                        "status_center_visibility",
                                        "always".to_string(),
                                        cx,
                                    );
                                });
                            }
                        },
                    ))
                    .child(Self::build_compact_btn(
                        "When active",
                        config.appearance.status_center_visibility == "active_only",
                        {
                            let v = view.clone();
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.set_string_setting(
                                        "status_center_visibility",
                                        "active_only".to_string(),
                                        cx,
                                    );
                                });
                            }
                        },
                    ))
                    .child(Self::build_compact_btn(
                        "Never",
                        config.appearance.status_center_visibility == "never",
                        {
                            let v = view.clone();
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.set_string_setting(
                                        "status_center_visibility",
                                        "never".to_string(),
                                        cx,
                                    );
                                });
                            }
                        },
                    )),
            )
            .into_any_element(),
        ];

        // Toolbar expander
        let v_goto_tb = view.clone();
        let toolbar_items: Vec<AnyElement> = vec![
            Self::settings_expander_row(
                "Show command labels alongside icons",
                Some("Display text labels next to icons in the top ribbon command bar"),
                Self::settings_toggle_switch(
                    config.appearance.show_toolbar_labels,
                    "show_toolbar_labels",
                    view.clone(),
                ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Customize toolbar buttons",
                Some("Choose which commands appear on the inner command bar ribbon"),
                Self::build_compact_btn("Customize Toolbar \u{E8A7}", false, move |_, _, cx| {
                    v_goto_tb.update(cx, |this, cx| {
                        this.set_settings_tab(SettingsTab::Toolbar, cx);
                    });
                }),
            )
            .into_any_element(),
        ];

        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(Self::settings_card(
                Some("\u{E790}"),
                "Theme",
                Some("Select the color theme used across the unibody shell"),
                theme_pills,
            ))
            .child(Self::settings_card(
                Some("\u{EF1F}"),
                "Backdrop material",
                Some("Select the window translucency material behind the app"),
                backdrop_pills,
            ))
            .child(Self::settings_expander(
                "appearance_theme_colors",
                data.ui_state.is_expanded("appearance_theme_colors"),
                "\u{E771}",
                "Background color & theme presets",
                Some(&format!("Active preset: {}", config.appearance.theme_preset)),
                None,
                theme_color_items,
                view.clone(),
            ))
            .child(Self::settings_card(
                Some("\u{E8D2}"),
                "Font family",
                Some("Typography used across file lists, breadcrumbs, and panels"),
                font_pills,
            ))
            .child(Self::settings_card(
                Some("\u{E8E9}"),
                "Font size",
                Some("Base font size in pixels for the interface"),
                font_size_ctrl,
            ))
            .child(Self::settings_card(
                Some("\u{E8AB}"),
                "Show tab actions button",
                Some("Display the open-tabs switcher and tab actions button in the tab bar"),
                Self::settings_toggle_switch(
                    config.appearance.show_tab_actions,
                    "show_tab_actions",
                    view.clone(),
                ),
            ))
            .child(Self::settings_expander(
                "appearance_address_bar",
                data.ui_state.is_expanded("appearance_address_bar"),
                "\u{E71B}",
                "Address bar",
                Some("Configure buttons shown in the navigation & omnibar row"),
                None,
                address_bar_items,
                view.clone(),
            ))
            .child(Self::settings_expander(
                "appearance_toolbar",
                data.ui_state.is_expanded("appearance_toolbar"),
                "\u{E712}",
                "Toolbar",
                Some("Configure the top command bar ribbon above the file area"),
                Some(
                    Self::settings_toggle_switch(
                        config.appearance.show_toolbar,
                        "show_toolbar",
                        view.clone(),
                    )
                    .into_any_element(),
                ),
                toolbar_items,
                view.clone(),
            ))
            .child(Self::settings_card(
                Some("\u{E946}"),
                "Show status bar",
                Some("Display item counts, selection size, Git branch, and zoom controls at the bottom"),
                Self::settings_toggle_switch(
                    config.appearance.show_status_bar,
                    "show_status_bar",
                    view.clone(),
                ),
            ))
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 3. LAYOUT PAGE (Files-community LayoutPage.xaml parity)
    // ─────────────────────────────────────────────────────────────────────────

}
