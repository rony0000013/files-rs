use super::*;

impl DialogsView {
    pub(super) fn build_rename_dialog(
        _index: usize,
        _current_name: &str,
        input: &TextInputState,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        let v_cancel = view.clone();
        let v_ok = view.clone();

        div()
            .flex_col()
            .gap(px(18.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .text_size(px(18.0))
                            .font_family(UiConstants::FONT_ICONS)
                            .text_color(rgb(0x60CDFF))
                            .child("\u{E8AC}"),
                    )
                    .child(
                        div()
                            .text_size(px(18.0))
                            .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                            .font_weight(FontWeight(600.0))
                            .child("Rename"),
                    ),
            )
            .child(
                div()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                            .child("Enter a new name:"),
                    )
                    .child(render_text_input(
                        "dialog-rename-input",
                        input,
                        "Enter a new name...",
                        true,
                        false,
                        TextInputMode::SingleLine,
                        TextInputStyle::dialog(),
                        view.clone(),
                        Rc::new(|app| {
                            if let Some(DialogType::Rename { ref mut input, .. }) =
                                app.state.active_dialog
                            {
                                Some(input)
                            } else {
                                None
                            }
                        }),
                        None,
                    )),
            )
            // WinUI 3 ContentDialog Footer
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(10.0))
                    .pt(px(14.0))
                    .border_t(px(1.0))
                    .border_color(rgba(UiConstants::DIVIDER_RGBA))
                    .child(Self::build_button("Rename", true, move |_, _, cx| {
                        v_ok.update(cx, |this, cx| this.confirm_rename_dialog(cx));
                    }))
                    .child(Self::build_button("Cancel", false, move |_, _, cx| {
                        v_cancel.update(cx, |this, cx| this.close_dialog(cx));
                    })),
            )
    }

    pub(super) fn build_add_item_dialog(
        is_folder: bool,
        input: &TextInputState,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        let v_cancel = view.clone();
        let v_ok = view.clone();
        let title = if is_folder { "Create new Folder" } else { "Create new File" };
        let default_placeholder = if is_folder { "New folder" } else { "New Text Document.txt" };
        let icon_glyph = if is_folder { "\u{E8B7}" } else { "\u{E8A5}" };
        let icon_color = if is_folder { 0xFFE680u32 } else { 0x60CDFFu32 };

        div()
            .flex_col()
            .gap(px(18.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .text_size(px(20.0))
                            .font_family(UiConstants::FONT_ICONS)
                            .text_color(rgb(icon_color))
                            .child(icon_glyph),
                    )
                    .child(
                        div()
                            .text_size(px(18.0))
                            .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                            .font_weight(FontWeight(600.0))
                            .child(title),
                    ),
            )
            .child(
                div()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                            .child("Enter an item name:"),
                    )
                    .child(render_text_input(
                        "dialog-add-item-input",
                        input,
                        default_placeholder,
                        true,
                        false,
                        TextInputMode::SingleLine,
                        TextInputStyle::dialog(),
                        view.clone(),
                        Rc::new(|app| {
                            if let Some(DialogType::AddItem { ref mut input, .. }) =
                                app.state.active_dialog
                            {
                                Some(input)
                            } else {
                                None
                            }
                        }),
                        None,
                    )),
            )
            // WinUI 3 ContentDialog Footer
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(10.0))
                    .pt(px(14.0))
                    .border_t(px(1.0))
                    .border_color(rgba(UiConstants::DIVIDER_RGBA))
                    .child(Self::build_button("Create", true, move |_, _, cx| {
                        v_ok.update(cx, |this, cx| this.confirm_add_item(cx));
                    }))
                    .child(Self::build_button("Cancel", false, move |_, _, cx| {
                        v_cancel.update(cx, |this, cx| this.close_dialog(cx));
                    })),
            )
    }

    pub(super) fn build_create_archive_dialog(
        state: &crate::ui::dialog_services::archive_dialog::CreateArchiveState,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        let v_cancel = view.clone();
        let v_ok = view.clone();
        let format_str = state.format.extension();
        let level_str = state.level.description();

        div()
            .flex_col()
            .gap(px(16.0))
            .child(
                div()
                    .text_size(AbsoluteLength::Pixels(px(18.0)))
                    .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                    .font_weight(FontWeight(600.0))
                    .child("Create Archive"),
            )
            .child(
                div()
                    .flex_col()
                    .gap(px(8.0))
                    .child(Self::build_settings_row("Format", format_str))
                    .child(Self::build_settings_row("Compression Level", level_str))
                    .child(Self::build_settings_row(
                        "Encryption",
                        if state.encrypt { "Enabled" } else { "Disabled" },
                    )),
            )
            .child(
                div()
                    .text_size(AbsoluteLength::Pixels(px(12.0)))
                    .text_color(rgb(UiConstants::TEXT_MUTED_RGB))
                    .child(format!(
                        "Destination: {}",
                        state.destination_path().display()
                    )),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.0))
                    .mt(px(8.0))
                    .child(Self::build_button("Cancel", false, move |_, _, cx| {
                        v_cancel.update(cx, |this, cx| this.close_dialog(cx));
                    }))
                    .child(Self::build_button(
                        "Create Archive",
                        true,
                        move |_, _, cx| {
                            v_ok.update(cx, |this, cx| this.confirm_create_archive(cx));
                        },
                    )),
            )
    }

    pub(super) fn build_create_shortcut_dialog(
        state: &crate::ui::dialog_services::shortcut_dialog::CreateShortcutState,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        let v_cancel = view.clone();
        let v_ok = view.clone();
        let target_name = state
            .target_path
            .file_name()
            .map_or("None", |s| s.to_str().unwrap_or("None"));

        div()
            .flex_col()
            .gap(px(16.0))
            .child(
                div()
                    .text_size(AbsoluteLength::Pixels(px(18.0)))
                    .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                    .font_weight(FontWeight(600.0))
                    .child("Create Shortcut"),
            )
            .child(
                div()
                    .flex_col()
                    .gap(px(8.0))
                    .child(Self::build_settings_row("Target", target_name))
                    .child(Self::build_settings_row("Name", &state.shortcut_name))
                    .child(Self::build_settings_row(
                        "Run as Admin",
                        if state.run_as_admin { "Yes" } else { "No" },
                    )),
            )
            .child(
                div()
                    .text_size(AbsoluteLength::Pixels(px(12.0)))
                    .text_color(rgb(UiConstants::TEXT_MUTED_RGB))
                    .child(format!("Location: {}", state.shortcut_directory.display())),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.0))
                    .mt(px(8.0))
                    .child(Self::build_button("Cancel", false, move |_, _, cx| {
                        v_cancel.update(cx, |this, cx| this.close_dialog(cx));
                    }))
                    .child(Self::build_button("Create", true, move |_, _, cx| {
                        v_ok.update(cx, |this, cx| this.confirm_create_shortcut(cx));
                    })),
            )
    }

    pub(super) fn build_decompress_archive_dialog(
        state: &crate::ui::dialog_services::decompress_dialog::DecompressState,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        use crate::ui::dialog_services::decompress_dialog::{
            DecompressInputField, FolderCheckState,
        };

        let v_close = view.clone();
        let v_cancel = view.clone();
        let v_ok = view.clone();
        let v_browse = view.clone();
        let v_pwd_show = view.clone();
        let v_expand_all = view.clone();
        let v_collapse_all = view.clone();
        let v_sel_all = view.clone();
        let v_desel_all = view.clone();
        let v_sub = view.clone();
        let v_overwrite = view.clone();
        let v_open_dest = view.clone();

        let archive_name = state
            .archive_path
            .file_name()
            .map_or("Unknown".to_string(), |s| s.to_string_lossy().to_string());
        let badge = if state.format_badge.is_empty() {
            "ARCHIVE".to_string()
        } else {
            state.format_badge.clone()
        };

        let dest_focused = state.focused_field == Some(DecompressInputField::Destination);
        let pwd_focused = state.focused_field == Some(DecompressInputField::Password);
        let resolved_preview = state.effective_destination_preview();

        let total_entries = state.contents.len();
        let selected_count = state.selected_count();
        let selected_size_str =
            crate::ui::components::status_bar::format_size(state.selected_size());
        let compressed_str = if state.compressed_size > 0 {
            crate::ui::components::status_bar::format_size(state.compressed_size)
        } else {
            "â€”".to_string()
        };
        let summary_text = if state.loading {
            "Scanning archive tree...".to_string()
        } else {
            format!(
                "{} / {} selected â€¢ {} (Archive {})",
                selected_count, total_entries, selected_size_str, compressed_str
            )
        };

        let render_checkbox = |id_str: &'static str,
                               checked: bool,
                               label: &'static str,
                               on_click: Box<dyn Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static>| {
            div()
                .id(SharedString::from(id_str))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .py(px(3.0))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, on_click)
                .child(
                    div()
                        .w(px(16.0))
                        .h(px(16.0))
                        .flex_shrink_0()
                        .rounded(px(4.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(if checked {
                            rgb(0x4CC2FF)
                        } else {
                            rgb(0x2D2D2D)
                        })
                        .border_1()
                        .border_color(if checked {
                            rgb(0x4CC2FF)
                        } else {
                            rgba(0xFFFFFF38u32)
                        })
                        .children(if checked {
                            Some(
                                div()
                                    .font_family(UiConstants::FONT_ICONS)
                                    .text_size(px(10.0))
                                    .text_color(rgb(0x000000))
                                    .child("\u{E73E}"),
                            )
                        } else {
                            None
                        }),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(rgb(0xECECEC))
                        .child(label),
                )
        };

        let tree_rows = state.visible_tree_rows();
        let total_tree_rows = tree_rows.len();
        let visible_limit = 220usize;
        let truncated_rows = total_tree_rows.saturating_sub(visible_limit);

        let info_row = |label: &'static str, value: &str| {
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(12.0))
                        .text_color(rgb(0x9E9E9E))
                        .child(label),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .text_right()
                        .text_size(px(12.5))
                        .font_weight(FontWeight(500.0))
                        .text_color(rgb(0xF3F3F3))
                        .truncate()
                        .child(value.to_string()),
                )
        };

        // Opaque WinUI 3 Fluent card shell matching CustomProperties visual polish (#1F1F1F / #272727 / #212121)
        div()
            .flex()
            .flex_col()
            .w(px(580.0))
            .bg(rgb(0x1F1F1F))
            .rounded(px(8.0))
            .overflow_hidden()
            // 1. Titlebar Strip
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .h(px(44.0))
                    .pl(px(18.0))
                    .pr(px(4.0))
                    .bg(rgb(0x1F1F1F))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .font_family(UiConstants::FONT_ICONS)
                                    .text_size(px(16.0))
                                    .text_color(rgb(0x4CC2FF))
                                    .child("\u{F012}"),
                            )
                            .child(
                                div()
                                    .text_size(px(15.0))
                                    .text_color(rgb(0xFFFFFF))
                                    .font_weight(FontWeight(600.0))
                                    .child("Extract Archive"),
                            )
                            .child(
                                div()
                                    .px(px(7.0))
                                    .py(px(1.5))
                                    .rounded(px(4.0))
                                    .bg(rgba(0x4CC2FF24u32))
                                    .border_1()
                                    .border_color(rgba(0x4CC2FF55u32))
                                    .text_size(px(10.5))
                                    .font_weight(FontWeight(600.0))
                                    .text_color(rgb(0x60CDFF))
                                    .child(badge),
                            ),
                    )
                    .child(
                        div()
                            .w(px(40.0))
                            .h(px(36.0))
                            .rounded(px(4.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(0xC42B1C)))
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                cx.stop_propagation();
                                v_close.update(cx, |this, cx| this.close_dialog(cx));
                            })
                            .child(
                                div()
                                    .font_family(UiConstants::FONT_ICONS)
                                    .text_size(px(10.0))
                                    .text_color(rgb(0xFFFFFF))
                                    .child("\u{E8BB}"),
                            ),
                    ),
            )
            // 2. Main Body Card Surface (#272727)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .p(px(18.0))
                    .gap(px(12.0))
                    .bg(rgb(0x272727))
                    .border_t(px(1.0))
                    .border_color(rgba(0xFFFFFF12u32))
                    // Archive summary card
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(5.0))
                            .px(px(12.0))
                            .py(px(9.0))
                            .rounded(px(6.0))
                            .bg(rgb(0x1E1E1E))
                            .border_1()
                            .border_color(rgba(0xFFFFFF12u32))
                            .child(info_row("Archive", &archive_name))
                            .child(info_row("Selection", &summary_text)),
                    )
                    // Archive Contents Tree Section
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .font_weight(FontWeight(600.0))
                                            .text_color(rgb(0xCCCCCC))
                                            .child("Archive contents (tree)"),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(6.0))
                                            .child(Self::build_compact_btn(
                                                "Expand All",
                                                false,
                                                move |_, _, cx| {
                                                    v_expand_all.update(cx, |this, cx| {
                                                        if let Some(
                                                            DialogType::DecompressArchive {
                                                                ref mut state,
                                                            },
                                                        ) = this.state.active_dialog
                                                        {
                                                            state.expand_all_folders();
                                                        }
                                                        cx.notify();
                                                    });
                                                },
                                            ))
                                            .child(Self::build_compact_btn(
                                                "Collapse All",
                                                false,
                                                move |_, _, cx| {
                                                    v_collapse_all.update(cx, |this, cx| {
                                                        if let Some(
                                                            DialogType::DecompressArchive {
                                                                ref mut state,
                                                            },
                                                        ) = this.state.active_dialog
                                                        {
                                                            state.collapse_all_folders();
                                                        }
                                                        cx.notify();
                                                    });
                                                },
                                            ))
                                            .child(Self::build_compact_btn(
                                                "Select All",
                                                false,
                                                move |_, _, cx| {
                                                    v_sel_all.update(cx, |this, cx| {
                                                        if let Some(
                                                            DialogType::DecompressArchive {
                                                                ref mut state,
                                                            },
                                                        ) = this.state.active_dialog
                                                        {
                                                            state.select_all();
                                                        }
                                                        cx.notify();
                                                    });
                                                },
                                            ))
                                            .child(Self::build_compact_btn(
                                                "Deselect All",
                                                false,
                                                move |_, _, cx| {
                                                    v_desel_all.update(cx, |this, cx| {
                                                        if let Some(
                                                            DialogType::DecompressArchive {
                                                                ref mut state,
                                                            },
                                                        ) = this.state.active_dialog
                                                        {
                                                            state.deselect_all();
                                                        }
                                                        cx.notify();
                                                    });
                                                },
                                            )),
                                    ),
                            )
                            .child(
                                div()
                                    .id("decompress-entries-scroll")
                                    .flex()
                                    .flex_col()
                                    .h(px(192.0))
                                    .track_scroll(&state.tree_scroll_handle.0)
                                    .overflow_y_scroll()
                                    .on_scroll(|_, _, cx| cx.stop_propagation())
                                    .rounded(px(6.0))
                                    .border_1()
                                    .border_color(rgba(0xFFFFFF16u32))
                                    .bg(rgb(0x181818))
                                    .p(px(6.0))
                                    .gap(px(1.0))
                                    .children(if state.loading {
                                        vec![div()
                                            .p(px(14.0))
                                            .text_size(px(12.5))
                                            .text_color(rgb(0xB4B4B4))
                                            .child("Reading archive index safely...")
                                            .into_any_element()]
                                    } else if tree_rows.is_empty() {
                                        vec![div()
                                            .p(px(14.0))
                                            .text_size(px(12.5))
                                            .text_color(rgb(0xB4B4B4))
                                            .child("Archive contains no extractable entries.")
                                            .into_any_element()]
                                    } else {
                                        let mut rows: Vec<AnyElement> = tree_rows
                                            .iter()
                                            .take(visible_limit)
                                            .enumerate()
                                            .map(|(row_i, row)| {
                                                let indent_px = (row.depth as f32) * 18.0;
                                                let is_dir = row.is_dir;
                                                let expanded = row.expanded;
                                                let folder_key = row.folder_key.clone();
                                                let desc = row.descendant_indices.clone();
                                                let check_state = if is_dir {
                                                    state.folder_check_state(&desc)
                                                } else if row
                                                    .entry_index
                                                    .is_some_and(|i| state.selected_entries.contains(&i))
                                                {
                                                    FolderCheckState::Checked
                                                } else {
                                                    FolderCheckState::Unchecked
                                                };
                                                let checked_bg = matches!(
                                                    check_state,
                                                    FolderCheckState::Checked
                                                        | FolderCheckState::Partial
                                                );
                                                let size_lbl = if is_dir {
                                                    format!(
                                                        "{} item{} â€¢ {}",
                                                        row.child_count,
                                                        if row.child_count == 1 { "" } else { "s" },
                                                        crate::ui::components::status_bar::format_size(
                                                            row.total_size,
                                                        )
                                                    )
                                                } else {
                                                    crate::ui::components::status_bar::format_size(
                                                        row.total_size,
                                                    )
                                                };

                                                let v_expand = view.clone();
                                                let v_check = view.clone();
                                                let folder_key_expand = folder_key.clone();
                                                let single_entry_idx = row.entry_index;

                                                div()
                                                    .id(SharedString::from(format!(
                                                        "decomp-tree-row-{}",
                                                        row_i
                                                    )))
                                                    .flex()
                                                    .flex_row()
                                                    .items_center()
                                                    .justify_between()
                                                    .h(px(26.0))
                                                    .pl(px(4.0 + indent_px))
                                                    .pr(px(8.0))
                                                    .rounded(px(4.0))
                                                    .hover(|s| s.bg(rgba(0xFFFFFF10u32)))
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .flex_row()
                                                            .items_center()
                                                            .gap(px(6.0))
                                                            .flex_1()
                                                            .min_w(px(0.0))
                                                            // Chevron toggle for folder nodes
                                                            .child(if is_dir {
                                                                div()
                                                                    .w(px(16.0))
                                                                    .h(px(20.0))
                                                                    .flex_shrink_0()
                                                                    .flex()
                                                                    .items_center()
                                                                    .justify_center()
                                                                    .rounded(px(3.0))
                                                                    .cursor_pointer()
                                                                    .hover(|s| {
                                                                        s.bg(rgba(0xFFFFFF18u32))
                                                                    })
                                                                    .on_mouse_down(
                                                                        MouseButton::Left,
                                                                        move |_, _, cx| {
                                                                            cx.stop_propagation();
                                                                            v_expand.update(
                                                                                cx,
                                                                                |this, cx| {
                                                                                    if let Some(
                                                                                        DialogType::DecompressArchive {
                                                                                            ref mut state,
                                                                                        },
                                                                                    ) = this
                                                                                        .state
                                                                                        .active_dialog
                                                                                    {
                                                                                        state.toggle_folder_expand(&folder_key_expand);
                                                                                    }
                                                                                    cx.notify();
                                                                                },
                                                                            );
                                                                        },
                                                                    )
                                                                    .child(
                                                                        div()
                                                                            .font_family(UiConstants::FONT_ICONS)
                                                                            .text_size(px(9.0))
                                                                            .text_color(rgb(0xCCCCCC))
                                                                            .child(if expanded {
                                                                                "\u{E70D}"
                                                                            } else {
                                                                                "\u{E76C}"
                                                                            }),
                                                                    )
                                                            } else {
                                                                div()
                                                                    .w(px(16.0))
                                                                    .h(px(20.0))
                                                                    .flex_shrink_0()
                                                            })
                                                            // Checkbox + icon + name clickable row
                                                            .child(
                                                                div()
                                                                    .flex()
                                                                    .flex_row()
                                                                    .items_center()
                                                                    .gap(px(7.0))
                                                                    .flex_1()
                                                                    .min_w(px(0.0))
                                                                    .cursor_pointer()
                                                                    .on_mouse_down(
                                                                        MouseButton::Left,
                                                                        move |_, _, cx| {
                                                                            v_check.update(
                                                                                cx,
                                                                                |this, cx| {
                                                                                    if let Some(
                                                                                        DialogType::DecompressArchive {
                                                                                            ref mut state,
                                                                                        },
                                                                                    ) = this
                                                                                        .state
                                                                                        .active_dialog
                                                                                    {
                                                                                        if is_dir {
                                                                                            state.toggle_folder_selection(&desc);
                                                                                        } else if let Some(idx) = single_entry_idx {
                                                                                            state.toggle_entry(idx);
                                                                                        }
                                                                                    }
                                                                                    cx.notify();
                                                                                },
                                                                            );
                                                                        },
                                                                    )
                                                                    .child(
                                                                        div()
                                                                            .w(px(14.0))
                                                                            .h(px(14.0))
                                                                            .flex_shrink_0()
                                                                            .rounded(px(3.0))
                                                                            .flex()
                                                                            .items_center()
                                                                            .justify_center()
                                                                            .bg(if checked_bg {
                                                                                rgb(0x4CC2FF)
                                                                            } else {
                                                                                rgb(0x2D2D2D)
                                                                            })
                                                                            .border_1()
                                                                            .border_color(if checked_bg {
                                                                                rgb(0x4CC2FF)
                                                                            } else {
                                                                                rgba(0xFFFFFF35u32)
                                                                            })
                                                                            .children(match check_state {
                                                                                FolderCheckState::Checked => Some(
                                                                                    div()
                                                                                        .font_family(UiConstants::FONT_ICONS)
                                                                                        .text_size(px(9.0))
                                                                                        .text_color(rgb(0x000000))
                                                                                        .child("\u{E73E}"),
                                                                                ),
                                                                                FolderCheckState::Partial => Some(
                                                                                    div()
                                                                                        .w(px(8.0))
                                                                                        .h(px(2.0))
                                                                                        .rounded(px(1.0))
                                                                                        .bg(rgb(0x000000)),
                                                                                ),
                                                                                FolderCheckState::Unchecked => None,
                                                                            }),
                                                                    )
                                                                    .child(
                                                                        div()
                                                                            .flex_shrink_0()
                                                                            .font_family(UiConstants::FONT_ICONS)
                                                                            .text_size(px(13.0))
                                                                            .text_color(if is_dir {
                                                                                rgb(0xF5C242)
                                                                            } else {
                                                                                rgb(0x9CDCFE)
                                                                            })
                                                                            .child(if is_dir {
                                                                                if expanded {
                                                                                    "\u{E838}"
                                                                                } else {
                                                                                    "\u{E8B7}"
                                                                                }
                                                                            } else {
                                                                                "\u{E7C3}"
                                                                            }),
                                                                    )
                                                                    .child(
                                                                        div()
                                                                            .flex_1()
                                                                            .min_w(px(0.0))
                                                                            .text_size(px(12.5))
                                                                            .text_color(rgb(0xF3F3F3))
                                                                            .truncate()
                                                                            .child(row.name.clone()),
                                                                    ),
                                                            ),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex_shrink_0()
                                                            .text_size(px(11.0))
                                                            .text_color(rgb(0xA6A6A6))
                                                            .pl(px(10.0))
                                                            .child(size_lbl),
                                                    )
                                                    .into_any_element()
                                            })
                                            .collect();
                                        if truncated_rows > 0 {
                                            rows.push(
                                                div()
                                                    .px(px(8.0))
                                                    .py(px(5.0))
                                                    .text_size(px(11.5))
                                                    .text_color(rgb(0x9E9E9E))
                                                    .child(format!(
                                                        "... {} more visible rows (all selected items still extract)",
                                                        truncated_rows
                                                    ))
                                                    .into_any_element(),
                                            );
                                        }
                                        rows
                                    }),
                            ),
                    )
                    // Destination folder path + Browse button
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(5.0))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight(600.0))
                                    .text_color(rgb(0xCCCCCC))
                                    .child("Destination folder"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .child(render_text_input(
                                                "decomp-dest-input",
                                                &state.destination_input,
                                                "Enter destination path...",
                                                dest_focused,
                                                false,
                                                TextInputMode::SingleLine,
                                                TextInputStyle::dialog(),
                                                view.clone(),
                                                Rc::new(|app| {
                                                    if let Some(DialogType::DecompressArchive {
                                                        ref mut state,
                                                    }) = app.state.active_dialog
                                                    {
                                                        Some(&mut state.destination_input)
                                                    } else {
                                                        None
                                                    }
                                                }),
                                                Some(Rc::new(|app, _win, _cx| {
                                                    if let Some(DialogType::DecompressArchive {
                                                        ref mut state,
                                                    }) = app.state.active_dialog
                                                    {
                                                        state.focused_field =
                                                            Some(DecompressInputField::Destination);
                                                    }
                                                })),
                                            )),
                                    )
                                    .child(Self::build_button(
                                        "Browse...",
                                        false,
                                        move |_, _, cx| {
                                            v_browse.update(cx, |this, cx| {
                                                this.browse_decompress_destination(cx);
                                            });
                                        },
                                    )),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(rgb(0xA6A6A6))
                                    .truncate()
                                    .child(format!("Output path: {}", resolved_preview.display())),
                            ),
                    )
                    // Options checkboxes
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(render_checkbox(
                                "decomp-opt-subfolder",
                                state.create_subfolder,
                                "Extract files into archive subfolder",
                                Box::new(move |_, _, cx| {
                                    v_sub.update(cx, |this, cx| {
                                        if let Some(DialogType::DecompressArchive {
                                            ref mut state,
                                        }) = this.state.active_dialog
                                        {
                                            state.create_subfolder = !state.create_subfolder;
                                        }
                                        cx.notify();
                                    });
                                }),
                            ))
                            .child(render_checkbox(
                                "decomp-opt-overwrite",
                                state.overwrite,
                                "Overwrite existing files without prompting",
                                Box::new(move |_, _, cx| {
                                    v_overwrite.update(cx, |this, cx| {
                                        if let Some(DialogType::DecompressArchive {
                                            ref mut state,
                                        }) = this.state.active_dialog
                                        {
                                            state.toggle_overwrite();
                                        }
                                        cx.notify();
                                    });
                                }),
                            ))
                            .child(render_checkbox(
                                "decomp-opt-open-dest",
                                state.open_destination,
                                "Show extracted files when complete",
                                Box::new(move |_, _, cx| {
                                    v_open_dest.update(cx, |this, cx| {
                                        if let Some(DialogType::DecompressArchive {
                                            ref mut state,
                                        }) = this.state.active_dialog
                                        {
                                            state.open_destination = !state.open_destination;
                                        }
                                        cx.notify();
                                    });
                                }),
                            )),
                    )
                    // Password row (properly flex-aligned so Show never wraps or clips)
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .w(px(76.0))
                                    .flex_shrink_0()
                                    .text_size(px(12.0))
                                    .text_color(rgb(0xCCCCCC))
                                    .child(if state.is_encrypted {
                                        "Password *:"
                                    } else {
                                        "Password:"
                                    }),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .child(render_text_input(
                                        "decomp-pwd-input",
                                        &state.password_input,
                                        if state.is_encrypted {
                                            "Required for encrypted entries"
                                        } else {
                                            "Optional (if encrypted)"
                                        },
                                        pwd_focused,
                                        !state.show_password,
                                        TextInputMode::SingleLine,
                                        TextInputStyle::compact_search(),
                                        view.clone(),
                                        Rc::new(|app| {
                                            if let Some(DialogType::DecompressArchive {
                                                ref mut state,
                                            }) = app.state.active_dialog
                                            {
                                                Some(&mut state.password_input)
                                            } else {
                                                None
                                            }
                                        }),
                                        Some(Rc::new(|app, _win, _cx| {
                                            if let Some(DialogType::DecompressArchive {
                                                ref mut state,
                                            }) = app.state.active_dialog
                                            {
                                                state.focused_field =
                                                    Some(DecompressInputField::Password);
                                            }
                                        })),
                                    )),
                            )
                            .child(div().flex_shrink_0().child(Self::build_compact_btn(
                                if state.show_password { "Hide" } else { "Show" },
                                state.show_password,
                                move |_, _, cx| {
                                    v_pwd_show.update(cx, |this, cx| {
                                        if let Some(DialogType::DecompressArchive {
                                            ref mut state,
                                        }) = this.state.active_dialog
                                        {
                                            state.toggle_password();
                                        }
                                        cx.notify();
                                    });
                                },
                            ))),
                    )
                    // Error banner if validation or scan failed
                    .children(state.error.as_ref().map(|err| {
                        div()
                            .p(px(8.0))
                            .rounded(px(5.0))
                            .bg(rgba(0xC42B1C33u32))
                            .border_1()
                            .border_color(rgba(0xFF6B6B66u32))
                            .text_size(px(12.0))
                            .text_color(rgb(0xFF9A9A))
                            .child(err.clone())
                    })),
            )
            // 3. Dedicated Footer Bar (#212121)
            .child(
                div()
                    .h(px(54.0))
                    .px(px(18.0))
                    .bg(rgb(0x212121))
                    .border_t(px(1.0))
                    .border_color(rgba(0xFFFFFF12u32))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_end()
                    .gap(px(10.0))
                    .child(Self::build_button("Cancel", false, move |_, _, cx| {
                        v_cancel.update(cx, |this, cx| this.close_dialog(cx));
                    }))
                    .child(Self::build_button("Extract", true, move |_, _, cx| {
                        v_ok.update(cx, |this, cx| this.execute_decompress_dialog(cx));
                    })),
            )
    }

    pub(super) fn build_sibling_dropdown(
        _parent_path: &crate::core::path_util::FilesPath,
        siblings: &[crate::core::path_util::FilesPath],
        view: Entity<crate::app::AppWindow>,
        _cx: &mut Context<crate::app::AppWindow>,
    ) -> impl IntoElement {
        let v_close = view.clone();
        let v_nav = Arc::new(view.clone());

        div()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .text_size(AbsoluteLength::Pixels(px(14.0)))
                    .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                    .font_weight(FontWeight(600.0))
                    .child("Folders in this location"),
            )
            .child(
                div()
                    .flex_col()
                    .max_h(px(300.0))
                    .overflow_hidden()
                    .children(siblings.iter().map(|sibling| {
                        let v_nav = v_nav.clone();
                        let name = sibling
                            .as_path()
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| sibling.as_path().to_string_lossy().into_owned());
                        let path = sibling.clone();
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .px(px(8.0))
                            .py(px(6.0))
                            .rounded(px(4.0))
                            .hover(|s| s.bg(rgba(0xFFFFFF15u32)))
                            .cursor_pointer()
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                let v_nav = v_nav.clone();
                                v_nav.update(cx, |this, cx| {
                                    this.navigate_to_sibling(path.clone(), cx);
                                });
                            })
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .font_family(UiConstants::FONT_MDL2)
                                    .text_color(rgb(UiConstants::ACCENT_COLOR_RGB))
                                    .child("\u{E8B7}"),
                            )
                            .child(
                                div()
                                    .text_size(AbsoluteLength::Pixels(px(13.0)))
                                    .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                                    .child(name),
                            )
                    })),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .mt(px(8.0))
                    .child(Self::build_button("Cancel", false, move |_, _, cx| {
                        v_close.update(cx, |this, cx| this.close_dialog(cx));
                    })),
            )
    }

}
