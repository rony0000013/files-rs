use super::*;

impl crate::ui::components::dialogs::DialogsView {
    pub(super) fn build_layout_settings(
        config: &crate::config::config::AppConfig,
        data: &SettingsPreReadData,
        view: Entity<crate::app::AppWindow>,
    ) -> Div {
        let layout_modes = [
            (ViewMode::Details, "Details"),
            (ViewMode::List, "List"),
            (ViewMode::Cards, "Cards"),
            (ViewMode::Grid, "Grid"),
            (ViewMode::Columns, "Columns"),
            (ViewMode::Tree, "Tree"),
        ];
        let mut mode_pills = div().flex().flex_row().gap(px(4.0)).flex_wrap();
        for (m, label) in layout_modes {
            let v = view.clone();
            let is_sel = config.view.default_view_mode == m && !config.view.adaptive_layout_enabled;
            mode_pills = mode_pills.child(Self::build_compact_btn(
                label,
                is_sel,
                move |_, _, cx| {
                    v.update(cx, |this, cx| {
                        this.state.settings.update(cx, |s, _| {
                            s.config.view.default_view_mode = m;
                            s.config.view.adaptive_layout_enabled = false;
                            let _ = s.config.save();
                        });
                        this.set_view_mode(m, cx);
                    });
                },
            ));
        }
        {
            let v = view.clone();
            mode_pills = mode_pills.child(Self::build_compact_btn(
                "Adaptive",
                config.view.adaptive_layout_enabled,
                move |_, _, cx| {
                    v.update(cx, |this, cx| {
                        this.toggle_setting("adaptive_layout_enabled", cx);
                    });
                },
            ));
        }

        // Sort By Expander
        let sort_cols = [
            (SortBy::Name, "Name"),
            (SortBy::DateModified, "Date modified"),
            (SortBy::DateCreated, "Date created"),
            (SortBy::Size, "Size"),
            (SortBy::Type, "Type"),
            (SortBy::Tag, "Tag"),
        ];
        let mut sort_pills = div().flex().flex_row().gap(px(4.0)).flex_wrap();
        for (col, label) in sort_cols {
            let v = view.clone();
            let col_clone = col.clone();
            let is_sel = config.view.sort_by == col;
            sort_pills = sort_pills.child(Self::build_compact_btn(
                label,
                is_sel,
                move |_, _, cx| {
                    let c = col_clone.clone();
                    v.update(cx, move |this, cx| {
                        let c_apply = c.clone();
                        let sync_all = this
                            .state
                            .settings
                            .read(cx)
                            .config()
                            .view
                            .sync_folder_preferences;
                        let has_override_primary = this
                            .state
                            .settings
                            .read(cx)
                            .config()
                            .has_folder_preferences(&this.state.main_view.primary_path);
                        if sync_all || !has_override_primary {
                            this.state.main_view.sort.column = c_apply.clone();
                            this.state.main_view.apply_sort();
                            this.state.main_view.bump_items_revision();
                        }
                        let has_override_secondary = this
                            .state
                            .settings
                            .read(cx)
                            .config()
                            .has_folder_preferences(&this.state.secondary_view.primary_path);
                        if sync_all || !has_override_secondary {
                            this.state.secondary_view.sort.column = c_apply;
                            this.state.secondary_view.apply_sort();
                            this.state.secondary_view.bump_items_revision();
                        }
                        this.state.settings.update(cx, |s, _| {
                            s.config.view.sort_by = c.clone();
                            let _ = s.config.save();
                        });
                        cx.notify();
                    });
                },
            ));
        }

        let sort_items: Vec<AnyElement> = vec![
            Self::settings_expander_row(
                "Sort in descending order",
                Some("Reverse default sort order (Z to A, newest first, largest first)"),
                Self::settings_toggle_switch(
                    !config.view.sort_ascending,
                    "sort_descending",
                    view.clone(),
                ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Sort priority",
                Some("Control how folders and files are ordered relative to each other"),
                div()
                    .flex()
                    .flex_row()
                    .gap(px(4.0))
                    .child(Self::build_compact_btn(
                        "Sort folders first",
                        config.view.sort_priority == "folders_first",
                        {
                            let v = view.clone();
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.set_string_setting(
                                        "sort_priority",
                                        "folders_first".to_string(),
                                        cx,
                                    );
                                });
                            }
                        },
                    ))
                    .child(Self::build_compact_btn(
                        "Sort files first",
                        config.view.sort_priority == "files_first",
                        {
                            let v = view.clone();
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.set_string_setting(
                                        "sort_priority",
                                        "files_first".to_string(),
                                        cx,
                                    );
                                });
                            }
                        },
                    ))
                    .child(Self::build_compact_btn(
                        "Sort files & folders together",
                        config.view.sort_priority == "together",
                        {
                            let v = view.clone();
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.set_string_setting(
                                        "sort_priority",
                                        "together".to_string(),
                                        cx,
                                    );
                                });
                            }
                        },
                    )),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Reset folder sort overrides",
                Some("Clear custom per-folder sorting and revert all folders to the default sort"),
                Self::build_compact_btn("Reset to Default", false, {
                    let v = view.clone();
                    move |_, _, cx| {
                        v.update(cx, |this, cx| {
                            let (def_col, def_asc, def_ff, def_files) = {
                                let mut res = (SortBy::Name, true, true, false);
                                this.state.settings.update(cx, |s, _| {
                                    s.config.folder_preferences.clear();
                                    res = (
                                        s.config.view.sort_by.clone(),
                                        s.config.view.sort_ascending,
                                        s.config.view.sort_priority == "folders_first",
                                        s.config.view.sort_priority == "files_first",
                                    );
                                    let _ = s.config.save();
                                });
                                res
                            };
                            for view_pane in [&mut this.state.main_view, &mut this.state.secondary_view] {
                                view_pane.sort.column = def_col.clone();
                                view_pane.sort.ascending = def_asc;
                                view_pane.sort.folders_first = def_ff;
                                view_pane.sort.files_first = def_files;
                                view_pane.apply_sort();
                                view_pane.bump_items_revision();
                            }
                            cx.notify();
                        });
                    }
                }),
            )
            .into_any_element(),
        ];

        // Group By Expander
        let group_cols = [
            (GroupColumn::None, "None"),
            (GroupColumn::Name, "Name"),
            (GroupColumn::DateModified, "Date modified"),
            (GroupColumn::DateCreated, "Date created"),
            (GroupColumn::Size, "Size"),
            (GroupColumn::FileType, "Type"),
            (GroupColumn::SyncStatus, "Sync status"),
            (GroupColumn::Tag, "Tag"),
        ];
        let mut group_pills = div().flex().flex_row().gap(px(4.0)).flex_wrap();
        for (gc, label) in group_cols {
            let v = view.clone();
            let is_sel = config.view.group_by == gc;
            group_pills = group_pills.child(Self::build_compact_btn(
                label,
                is_sel,
                move |_, _, cx| {
                    v.update(cx, move |this, cx| {
                        this.state.main_view.group_by = gc;
                        this.state.main_view.collapsed_groups.clear();
                        this.state.settings.update(cx, |s, _| {
                            s.config.view.group_by = gc;
                            let _ = s.config.save();
                        });
                        cx.notify();
                    });
                },
            ));
        }

        let group_items: Vec<AnyElement> = vec![
            Self::settings_expander_row(
                "Group in descending order",
                None,
                Self::settings_toggle_switch(
                    !config.view.group_ascending,
                    "group_descending",
                    view.clone(),
                ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Group by date unit",
                Some("Granularity when grouping by Date modified or Date created"),
                div()
                    .flex()
                    .flex_row()
                    .gap(px(4.0))
                    .child(Self::build_compact_btn(
                        "Year",
                        config.view.group_by_date_unit == "year",
                        {
                            let v = view.clone();
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.set_string_setting(
                                        "group_by_date_unit",
                                        "year".to_string(),
                                        cx,
                                    );
                                });
                            }
                        },
                    ))
                    .child(Self::build_compact_btn(
                        "Month",
                        config.view.group_by_date_unit == "month",
                        {
                            let v = view.clone();
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.set_string_setting(
                                        "group_by_date_unit",
                                        "month".to_string(),
                                        cx,
                                    );
                                });
                            }
                        },
                    ))
                    .child(Self::build_compact_btn(
                        "Day",
                        config.view.group_by_date_unit == "day",
                        {
                            let v = view.clone();
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.set_string_setting(
                                        "group_by_date_unit",
                                        "day".to_string(),
                                        cx,
                                    );
                                });
                            }
                        },
                    )),
            )
            .into_any_element(),
        ];

        // Columns Expander
        let column_items: Vec<AnyElement> = vec![
            Self::settings_expander_row(
                "Date modified column",
                None,
                Self::settings_toggle_switch(
                    config.view.show_date_column,
                    "show_date_column",
                    view.clone(),
                ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Date created column",
                None,
                Self::settings_toggle_switch(
                    config.view.show_date_created_column,
                    "show_date_created_column",
                    view.clone(),
                ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Type column",
                None,
                Self::settings_toggle_switch(
                    config.view.show_type_column,
                    "show_type_column",
                    view.clone(),
                ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Size column",
                None,
                Self::settings_toggle_switch(
                    config.view.show_size_column,
                    "show_size_column",
                    view.clone(),
                ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "File tag column",
                None,
                Self::settings_toggle_switch(
                    config.view.show_tag_column,
                    "show_tag_column",
                    view.clone(),
                ),
            )
            .into_any_element(),
        ];

        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(Self::settings_card(
                Some("\u{E621}"),
                "Sync folder preferences across directories",
                Some("Use the same layout, sorting, and grouping mode across every folder"),
                Self::settings_toggle_switch(
                    config.view.sync_folder_preferences,
                    "sync_folder_preferences",
                    view.clone(),
                ),
            ))
            .child(Self::settings_card(
                Some("\u{E8BA}"),
                "Layout type",
                Some("Default layout mode for directories"),
                mode_pills,
            ))
            .child(Self::settings_section_heading("Sorting & grouping"))
            .child(Self::settings_expander(
                "layout_sort",
                data.ui_state.is_expanded("layout_sort"),
                "\u{E8CB}",
                "Sort by",
                Some("Default sort column and priority"),
                Some(sort_pills.into_any_element()),
                sort_items,
                view.clone(),
            ))
            .child(Self::settings_expander(
                "layout_group",
                data.ui_state.is_expanded("layout_group"),
                "\u{F168}",
                "Group by",
                Some("Default item grouping column"),
                Some(group_pills.into_any_element()),
                group_items,
                view.clone(),
            ))
            .child(Self::settings_section_heading("Details View"))
            .child(Self::settings_card(
                Some("\u{E784}"),
                "Auto-size columns in Details layout",
                Some("Automatically adjust column widths to fit visible filenames and metadata"),
                Self::settings_toggle_switch(
                    config.view.auto_size_columns,
                    "auto_size_columns",
                    view.clone(),
                ),
            ))
            .child(Self::settings_expander(
                "layout_columns",
                data.ui_state.is_expanded("layout_columns"),
                "\u{E71D}",
                "Columns",
                Some("Toggle which columns are displayed in Details layout"),
                None,
                column_items,
                view.clone(),
            ))
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 4. FILES & FOLDERS PAGE (Files-community FoldersPage.xaml parity)
    // ─────────────────────────────────────────────────────────────────────────

    pub(super) fn build_folders_settings(
        config: &crate::config::config::AppConfig,
        data: &SettingsPreReadData,
        view: Entity<crate::app::AppWindow>,
    ) -> Div {
        let hidden_items: Vec<AnyElement> = vec![
            Self::settings_expander_row(
                "Show hidden files and folders",
                Some("Display files and folders marked with the Hidden attribute (Ctrl+H)"),
                Self::settings_toggle_switch(
                    config.preferences.show_hidden_files,
                    "show_hidden_files",
                    view.clone(),
                ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Show dot files",
                Some("Display files and directories starting with a period (e.g. .git, .env)"),
                Self::settings_toggle_switch(
                    config.preferences.show_dot_files,
                    "show_dot_files",
                    view.clone(),
                ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Show protected operating system files",
                Some("Display critical system files marked with FILE_ATTRIBUTE_SYSTEM"),
                Self::settings_toggle_switch(
                    config.preferences.show_system_files,
                    "show_system_files",
                    view.clone(),
                ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Show alternate data streams (ADS)",
                Some("Display NTFS Alternate Data Streams attached to files"),
                Self::settings_toggle_switch(
                    config.preferences.show_alternate_data_streams,
                    "show_alternate_data_streams",
                    view.clone(),
                ),
            )
            .into_any_element(),
        ];

        let single_click_items: Vec<AnyElement> = vec![
            Self::settings_expander_row(
                "Files",
                Some("Open files with a single click instead of double-clicking"),
                Self::settings_toggle_switch(
                    config.actions.open_files_with_single_click,
                    "open_files_with_single_click",
                    view.clone(),
                ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Folders",
                Some("Navigate into folders with a single click instead of double-clicking"),
                Self::settings_toggle_switch(
                    config.actions.open_folders_with_single_click,
                    "open_folders_with_single_click",
                    view.clone(),
                ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Open folders with a single click in Columns view",
                Some("Expand Miller column directories immediately on single click"),
                Self::settings_toggle_switch(
                    config.actions.open_folders_in_columns_with_single_click,
                    "open_folders_in_columns_with_single_click",
                    view.clone(),
                ),
            )
            .into_any_element(),
        ];

        let cached_folders = crate::storage::folder_size::cached_folder_count();
        let is_indexing_drives = crate::storage::folder_size::is_drive_indexing();
        let cache_status_desc = if is_indexing_drives {
            format!(
                "Indexing local drives in background... ({} folders cached so far)",
                cached_folders
            )
        } else {
            format!(
                "{} folders stored in persistent mtime-hashed index (unchanged folders are never recomputed)",
                cached_folders
            )
        };

        let calc_size_items: Vec<AnyElement> = vec![
            Self::settings_expander_row(
                "Index all drives once & update incrementally",
                Some("Pre-index folder sizes across all local drives in the background and only recompute folders when their contents change"),
                Self::settings_toggle_switch(
                    config.view.index_all_drives_folder_sizes,
                    "index_all_drives_folder_sizes",
                    view.clone(),
                ),
            )
            .into_any_element(),
            Self::settings_expander_row(
                "Persistent Folder Size Cache",
                Some(&cache_status_desc),
                div()
                    .flex()
                    .flex_row()
                    .gap(px(6.0))
                    .child(Self::build_compact_btn(
                        if is_indexing_drives {
                            "Indexing Drives..."
                        } else {
                            "Index All Drives Now"
                        },
                        is_indexing_drives,
                        {
                            let v = view.clone();
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.trigger_index_all_drives(true, cx);
                                });
                            }
                        },
                    ))
                    .child(Self::build_compact_btn(
                        "Clear Cache",
                        false,
                        {
                            let v = view.clone();
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.clear_folder_size_cache(cx);
                                });
                            }
                        },
                    )),
            )
            .into_any_element(),
        ];

        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(Self::settings_section_heading("Display"))
            .child(Self::settings_expander(
                "folders_hidden",
                data.ui_state.is_expanded("folders_hidden"),
                "\u{E7B3}",
                "Hidden items",
                Some("Control visibility of hidden, dot, system, and ADS files"),
                None,
                hidden_items,
                view.clone(),
            ))
            .child(Self::settings_card(
                Some("\u{E8F9}"),
                "Show file extensions",
                Some("Display file type extensions (e.g. .rs, .docx, .png) at the end of filenames"),
                Self::settings_toggle_switch(
                    config.preferences.show_file_extensions,
                    "show_file_extensions",
                    view.clone(),
                ),
            ))
            .child(Self::settings_card(
                Some("\u{E91B}"),
                "Show thumbnails",
                Some("Extract rich image, document, and video previews for file icons"),
                Self::settings_toggle_switch(
                    config.preferences.show_thumbnails,
                    "show_thumbnails",
                    view.clone(),
                ),
            ))
            .child(Self::settings_card(
                Some("\u{E73A}"),
                "Show checkboxes when selecting items",
                Some("Display multi-select checkboxes next to items in Details, List, and Grid views"),
                Self::settings_toggle_switch(
                    config.preferences.show_checkboxes_when_selecting,
                    "show_checkboxes_when_selecting",
                    view.clone(),
                ),
            ))
            .child(Self::settings_card(
                Some("\u{E7C5}"),
                "Show command and button tooltips",
                Some("Show informative hover tooltips with names and keyboard shortcuts on buttons and icons"),
                Self::settings_toggle_switch(
                    config.preferences.show_button_tooltips,
                    "show_button_tooltips",
                    view.clone(),
                ),
            ))
            .child(Self::settings_section_heading("Behaviors"))
            .child(Self::settings_expander(
                "folders_single_click",
                data.ui_state.is_expanded("folders_single_click"),
                "\u{ED25}",
                "Single-click to open",
                Some("Configure single-click vs double-click activation for files and folders"),
                None,
                single_click_items,
                view.clone(),
            ))
            .child(Self::settings_card(
                Some("\u{E710}"),
                "Open folders in a new tab",
                Some("Open double-clicked folders in a new tab instead of navigating in-place"),
                Self::settings_toggle_switch(
                    config.actions.open_folders_in_new_tab,
                    "open_folders_in_new_tab",
                    view.clone(),
                ),
            ))
            .child(Self::settings_card(
                Some("\u{E74D}"),
                "Show confirmation dialog when deleting items",
                Some("Choose when to prompt before moving items to Trash or permanently deleting"),
                div()
                    .flex()
                    .flex_row()
                    .gap(px(4.0))
                    .child(Self::build_compact_btn(
                        "Always",
                        config.preferences.delete_confirmation_policy == "always",
                        {
                            let v = view.clone();
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.set_string_setting(
                                        "delete_confirmation_policy",
                                        "always".to_string(),
                                        cx,
                                    );
                                });
                            }
                        },
                    ))
                    .child(Self::build_compact_btn(
                        "Permanent deletion only",
                        config.preferences.delete_confirmation_policy == "permanent_only",
                        {
                            let v = view.clone();
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.set_string_setting(
                                        "delete_confirmation_policy",
                                        "permanent_only".to_string(),
                                        cx,
                                    );
                                });
                            }
                        },
                    ))
                    .child(Self::build_compact_btn(
                        "Never",
                        config.preferences.delete_confirmation_policy == "never",
                        {
                            let v = view.clone();
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.set_string_setting(
                                        "delete_confirmation_policy",
                                        "never".to_string(),
                                        cx,
                                    );
                                });
                            }
                        },
                    )),
            ))
            .child(Self::settings_card(
                Some("\u{E8AC}"),
                "Show warning when changing file extension",
                Some("Warn before renaming a file in a way that changes its extension"),
                Self::settings_toggle_switch(
                    config.preferences.show_file_extension_warning,
                    "show_file_extension_warning",
                    view.clone(),
                ),
            ))
            .child(Self::settings_card(
                Some("\u{E8B3}"),
                "Select files and folders on hover",
                Some("Automatically select items when hovering the mouse pointer over them"),
                Self::settings_toggle_switch(
                    config.actions.select_files_on_hover,
                    "select_files_on_hover",
                    view.clone(),
                ),
            ))
            .child(Self::settings_card(
                Some("\u{E8B0}"),
                "Double-click blank space to go up",
                Some("Double-clicking empty background space in a folder navigates to its parent folder"),
                Self::settings_toggle_switch(
                    config.actions.double_click_empty_space_go_up,
                    "double_click_empty_space_go_up",
                    view.clone(),
                ),
            ))
            .child(Self::settings_card(
                Some("\u{ECE7}"),
                "Scroll to previous folder when navigating up",
                Some("Automatically scroll to and highlight the child folder you just came from"),
                Self::settings_toggle_switch(
                    config.actions.scroll_to_previous_folder_when_navigating_up,
                    "scroll_to_previous_folder_when_navigating_up",
                    view.clone(),
                ),
            ))
            .child(Self::settings_card(
                Some("\u{E67A}"),
                "Size format",
                Some("Choose binary (KiB/MiB/GiB) or decimal (KB/MB/GB) units"),
                div()
                    .flex()
                    .flex_row()
                    .gap(px(4.0))
                    .child(Self::build_compact_btn(
                        "Binary (KiB / MiB / GiB)",
                        config.preferences.size_unit_format == "binary",
                        {
                            let v = view.clone();
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.set_string_setting(
                                        "size_unit_format",
                                        "binary".to_string(),
                                        cx,
                                    );
                                });
                            }
                        },
                    ))
                    .child(Self::build_compact_btn(
                        "Decimal (KB / MB / GB)",
                        config.preferences.size_unit_format == "decimal",
                        {
                            let v = view.clone();
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.set_string_setting(
                                        "size_unit_format",
                                        "decimal".to_string(),
                                        cx,
                                    );
                                });
                            }
                        },
                    ))
                    .child(Self::build_compact_btn(
                        "Exact Bytes",
                        config.preferences.size_unit_format == "bytes",
                        {
                            let v = view.clone();
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.set_string_setting(
                                        "size_unit_format",
                                        "bytes".to_string(),
                                        cx,
                                    );
                                });
                            }
                        },
                    )),
            ))
            .child(Self::settings_expander(
                "folders_sizes",
                data.ui_state.is_expanded("folders_sizes"),
                "\u{EE40}",
                "Calculate folder sizes",
                Some("Compute recursive directory sizes in the background"),
                Some(
                    Self::settings_toggle_switch(
                        config.view.calculate_folder_sizes,
                        "calculate_folder_sizes",
                        view.clone(),
                    )
                    .into_any_element(),
                ),
                calc_size_items,
                view.clone(),
            ))
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 5. ACTIONS PAGE (Files-community ActionsPage.xaml + Keyboard & Mouse Combinations)
    // ─────────────────────────────────────────────────────────────────────────

}
