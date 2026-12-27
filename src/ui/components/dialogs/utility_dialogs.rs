use super::*;
use gpui::prelude::FluentBuilder;

impl DialogsView {
    pub(super) fn build_dynamic_dialog(
        title: &str,
        message: &str,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        let v_ok = view.clone();

        div()
            .flex_col()
            .gap(px(16.0))
            .child(
                div()
                    .text_size(AbsoluteLength::Pixels(px(18.0)))
                    .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                    .font_weight(FontWeight(600.0))
                    .child(title.to_string()),
            )
            .child(
                div()
                    .text_size(AbsoluteLength::Pixels(px(14.0)))
                    .text_color(rgb(UiConstants::TEXT_SECONDARY_RGB))
                    .child(message.to_string()),
            )
            // Buttons
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.0))
                    .mt(px(8.0))
                    .child(Self::build_button("OK", true, move |_, _, cx| {
                        v_ok.update(cx, |this, cx| this.close_dialog(cx));
                    })),
            )
    }

    pub(super) fn build_item_properties_dialog(
        item: &crate::domain::metadata::FileItem,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        use crate::storage::storage::FileType;
        use crate::ui::views::helpers::format_size;

        let v_ok = view.clone();
        let kind = if matches!(item.file_type, FileType::Directory) {
            "Folder"
        } else {
            "File"
        };
        let rows: Vec<(String, String)> = vec![
            ("Name".to_string(), item.name.clone()),
            ("Type".to_string(), kind.to_string()),
            ("Size".to_string(), format_size(item.size)),
            (
                "Hidden".to_string(),
                if item.is_hidden { "Yes" } else { "No" }.to_string(),
            ),
            (
                "Location".to_string(),
                item.path.to_string_lossy().into_owned(),
            ),
        ];

        div()
            .flex_col()
            .gap(px(12.0))
            .child(
                div()
                    .text_size(AbsoluteLength::Pixels(px(18.0)))
                    .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                    .font_weight(FontWeight(600.0))
                    .child("Properties"),
            )
            .children(rows.into_iter().map(|(label, value)| {
                div()
                    .flex()
                    .gap(px(12.0))
                    .child(
                        div()
                            .w(px(90.0))
                            .flex_shrink_0()
                            .text_size(AbsoluteLength::Pixels(px(13.0)))
                            .text_color(rgb(UiConstants::TEXT_SECONDARY_RGB))
                            .child(label),
                    )
                    .child(
                        div()
                            .text_size(AbsoluteLength::Pixels(px(13.0)))
                            .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                            .child(value),
                    )
            }))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.0))
                    .mt(px(8.0))
                    .child(Self::build_button("OK", true, move |_, _, cx| {
                        v_ok.update(cx, |this, cx| this.close_dialog(cx));
                    })),
            )
    }

    pub(super) fn build_bulk_rename_dialog(
        indices: &[usize],
        preview_names: &[String],
        find_input: &TextInputState,
        replace_input: &TextInputState,
        focused_field: usize,
        use_regex: bool,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        let v_cancel = view.clone();
        let v_apply = view.clone();
        let v_find = view.clone();
        let v_replace = view.clone();
        let v_regex = view.clone();
        let count = indices.len();

        let plan = crate::app::AppWindow::compute_bulk_rename_plan(
            preview_names,
            &find_input.text,
            &replace_input.text,
            use_regex,
        );
        let (preview_rows, plan_err, can_apply) = match &plan {
            Ok(pairs) => {
                let rows: Vec<(String, String)> = pairs
                    .iter()
                    .take(5)
                    .map(|(i, new_name)| (preview_names[*i].clone(), new_name.clone()))
                    .collect();
                (rows, None, !pairs.is_empty())
            }
            Err(err) => (Vec::new(), Some(err.clone()), false),
        };

        let find_style = TextInputStyle::dialog();
        let find_mutator: crate::ui::components::text_input::TextInputMutator =
            Rc::new(|this| match this.state.active_dialog {
                Some(DialogType::BulkRename {
                    ref mut find_input, ..
                }) => Some(find_input),
                _ => None,
            });
        let replace_mutator: crate::ui::components::text_input::TextInputMutator =
            Rc::new(|this| match this.state.active_dialog {
                Some(DialogType::BulkRename {
                    ref mut replace_input,
                    ..
                }) => Some(replace_input),
                _ => None,
            });

        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .p(px(20.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(AbsoluteLength::Pixels(px(18.0)))
                            .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                            .font_weight(FontWeight(600.0))
                            .child(format!("Bulk Rename ({count} items)")),
                    )
                    .child(
                        div()
                            .id("bulk-rename-regex-toggle")
                            .px(px(10.0))
                            .py(px(4.0))
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .border_1()
                            .border_color(if use_regex {
                                rgba(UiConstants::ACCENT_RGBA)
                            } else {
                                rgba(UiConstants::STROKE_RGBA)
                            })
                            .bg(if use_regex {
                                rgba(UiConstants::ACCENT_RGBA)
                            } else {
                                rgba(0xFFFFFF10u32)
                            })
                            .text_size(px(12.0))
                            .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                cx.stop_propagation();
                                v_regex.update(cx, |this, cx| this.toggle_bulk_rename_regex(cx));
                            })
                            .child(".* Regex"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(rgb(UiConstants::TEXT_SECONDARY_RGB))
                                    .child(if use_regex { "Find (regex)" } else { "Find" }),
                            )
                            .child(
                                div()
                                    .id("bulk-rename-find-input")
                                    .cursor_text()
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        cx.stop_propagation();
                                        v_find.update(cx, |this, cx| {
                                            this.set_bulk_rename_focus(0, cx);
                                        });
                                    })
                                    .child(render_text_input(
                                        "bulk-rename-find",
                                        find_input,
                                        if use_regex {
                                            "e.g. ^IMG_(\\d+)"
                                        } else {
                                            "text to find"
                                        },
                                        focused_field == 0,
                                        false,
                                        TextInputMode::SingleLine,
                                        find_style.clone(),
                                        view.clone(),
                                        find_mutator,
                                        None,
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(rgb(UiConstants::TEXT_SECONDARY_RGB))
                                    .child("Replace"),
                            )
                            .child(
                                div()
                                    .id("bulk-rename-replace-input")
                                    .cursor_text()
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        cx.stop_propagation();
                                        v_replace.update(cx, |this, cx| {
                                            this.set_bulk_rename_focus(1, cx);
                                        });
                                    })
                                    .child(render_text_input(
                                        "bulk-rename-replace",
                                        replace_input,
                                        if use_regex {
                                            "e.g. Photo_$1"
                                        } else {
                                            "replacement text"
                                        },
                                        focused_field == 1,
                                        false,
                                        TextInputMode::SingleLine,
                                        find_style,
                                        view.clone(),
                                        replace_mutator,
                                        None,
                                    )),
                            ),
                    ),
            )
            .when_some(plan_err, |el, err| {
                el.child(
                    div()
                        .text_size(px(12.0))
                        .text_color(rgb(0xFF6B6B))
                        .child(err),
                )
            })
            .when(!preview_rows.is_empty(), |el| {
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(3.0))
                        .p(px(8.0))
                        .rounded(px(6.0))
                        .bg(rgba(0xFFFFFF08u32))
                        .border_1()
                        .border_color(rgba(UiConstants::CARD_STROKE_RGBA))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(rgb(UiConstants::TEXT_MUTED_RGB))
                                .child("Preview (first 5 changes)"),
                        )
                        .children(preview_rows.into_iter().map(|(old_n, new_n)| {
                            div()
                                .flex()
                                .flex_row()
                                .gap(px(6.0))
                                .text_size(px(12.0))
                                .child(
                                    div()
                                        .text_color(rgb(UiConstants::TEXT_MUTED_RGB))
                                        .child(old_n),
                                )
                                .child(
                                    div()
                                        .text_color(rgb(UiConstants::ACCENT_COLOR_RGB))
                                        .child("→"),
                                )
                                .child(
                                    div()
                                        .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                                        .child(new_n),
                                )
                        })),
                )
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.0))
                    .child(Self::build_button("Cancel", false, {
                        let v = v_cancel.clone();
                        move |_, _, cx| {
                            v.update(cx, |this, cx| this.close_dialog(cx));
                        }
                    }))
                    .child(Self::build_button("Rename All", can_apply, {
                        let v = v_apply.clone();
                        move |_, _, cx| {
                            if can_apply {
                                v.update(cx, |this, cx| this.confirm_bulk_rename_dialog(cx));
                            }
                        }
                    })),
            )
    }

    pub(crate) fn build_settings_row(label: &str, value: &str) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .justify_between()
            .py(px(4.0))
            .border_b_1()
            .border_color(rgba(UiConstants::DIVIDER_RGBA))
            .child(
                div()
                    .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                    .child(label.to_string()),
            )
            .child(
                div()
                    .text_color(rgb(UiConstants::TEXT_MUTED_RGB))
                    .child(value.to_string()),
            )
    }

    pub(crate) fn build_button(
        label: &str,
        primary: bool,
        on_click: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        let mut btn = div()
            .min_w(px(84.0))
            .h(px(32.0))
            .px(px(16.0))
            .rounded(px(4.0))
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(13.0))
            .font_weight(FontWeight(500.0))
            .on_mouse_down(MouseButton::Left, on_click);

        if primary {
            btn = btn
                .bg(rgb(0x0078D4))
                .text_color(rgb(0xFFFFFF))
                .hover(|s| s.bg(rgb(0x1084E3)));
        } else {
            btn = btn
                .bg(rgba(0xFFFFFF10u32))
                .border(px(1.0))
                .border_color(rgba(UiConstants::STROKE_RGBA))
                .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                .hover(|s| s.bg(rgba(0xFFFFFF1Au32)));
        }
        btn.child(label.to_string())
    }

    /// Build zoom slider / view mode switcher popover (WinUI 3 Fluent + File Pilot inspired)
    pub(super) fn build_zoom_slider(
        current_zoom: f32,
        current_mode: crate::config::config::ViewMode,
        _is_locked: bool,
        view: Entity<crate::app::AppWindow>,
        _cx: &mut Context<crate::app::AppWindow>,
    ) -> impl IntoElement {
        use crate::config::config::ViewMode;

        struct MenuItem {
            name: &'static str,
            icon: &'static str,
            mode: ViewMode,
            is_active: bool,
            divider_after: bool,
        }

        let items = vec![
            MenuItem {
                name: "Icons",
                icon: "\u{E80A}",
                mode: ViewMode::Grid,
                is_active: matches!(current_mode, ViewMode::Grid),
                divider_after: false,
            },
            MenuItem {
                name: "Cards",
                icon: "\u{E8A9}",
                mode: ViewMode::Cards,
                is_active: matches!(current_mode, ViewMode::Cards),
                divider_after: false,
            },
            MenuItem {
                name: "Columns",
                icon: "\u{E8F1}",
                mode: ViewMode::Columns,
                is_active: matches!(current_mode, ViewMode::Columns),
                divider_after: false,
            },
            MenuItem {
                name: "List",
                icon: "\u{EA37}",
                mode: ViewMode::List,
                is_active: matches!(current_mode, ViewMode::List),
                divider_after: false,
            },
            MenuItem {
                name: "Details",
                icon: "\u{E8FD}",
                mode: ViewMode::Details,
                is_active: matches!(current_mode, ViewMode::Details),
                divider_after: false,
            },
            MenuItem {
                name: "Tree",
                icon: "\u{F0E2}",
                mode: ViewMode::Tree,
                is_active: matches!(current_mode, ViewMode::Tree),
                divider_after: false,
            },
        ];

        // Fixed dialog height for 6 view mode items
        let dialog_ht = 196.0;
        let pad_y = 8.0;
        let inner_ht = dialog_ht - pad_y * 2.0; // 180.0
        let track_h = 164.0;
        let thumb_travel = track_h - 16.0; // 148.0
        let clamped_zoom = current_zoom.clamp(0.0, 1.0);
        let thumb_pos_ratio = 1.0 - clamped_zoom;
        let v_wheel = view.clone();

        div()
            .id("zoom-slider-flyout")
            .flex()
            .flex_row()
            .w_full()
            .h(px(dialog_ht))
            .p(px(pad_y))
            .gap(px(6.0))
            .on_scroll(move |event, _win, cx| {
                cx.stop_propagation();
                let delta = event.delta.pixel_delta(px(22.0));
                let delta_y: f32 = delta.y.into();
                if delta_y.abs() < 0.25 {
                    return;
                }
                let step = if delta_y > 0.0 { 0.05 } else { -0.05 };
                v_wheel.update(cx, |this, cx| {
                    let next = (this.state.main_view.zoom_level + step).clamp(0.0, 1.0);
                    this.set_zoom_level(next, cx);
                });
            })
            .child(
                // LEFT: 5 View mode items
                div()
                    .flex()
                    .flex_col()
                    .justify_between()
                    .flex_grow(1.0)
                    .h(px(inner_ht))
                    .children(items.into_iter().map(|item| {
                        let is_active = item.is_active;
                        let v_btn = view.clone();
                        let mode = item.mode;
                        let divider_after = item.divider_after;

                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(10.0))
                                    .px(px(8.0))
                                    .py(px(4.0))
                                    .rounded(px(5.0))
                                    .bg(if is_active {
                                        rgba(UiConstants::ACCENT_RGBA)
                                    } else {
                                        rgba(0x00000000u32)
                                    })
                                    .cursor_pointer()
                                    .hover(|s| {
                                        s.bg(if is_active {
                                            rgba(UiConstants::ACCENT_RGBA)
                                        } else {
                                            rgba(0xFFFFFF12u32)
                                        })
                                    })
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        let mode = mode;
                                        v_btn.update(cx, |this, cx| {
                                            this.set_view_mode(mode, cx);
                                        });
                                    })
                                    .child(
                                        div()
                                            .text_size(px(13.5))
                                            .font_family(UiConstants::FONT_ICONS)
                                            .text_color(if is_active {
                                                rgb(0xFFFFFF)
                                            } else {
                                                rgba(UiConstants::TEXT_SECONDARY_RGBA)
                                            })
                                            .child(item.icon),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .font_weight(if is_active {
                                                FontWeight(600.0)
                                            } else {
                                                FontWeight(400.0)
                                            })
                                            .text_color(if is_active {
                                                rgb(0xFFFFFF)
                                            } else {
                                                rgba(UiConstants::TEXT_PRIMARY_RGBA)
                                            })
                                            .child(item.name),
                                    ),
                            )
                            .children(if divider_after {
                                Some(
                                    div()
                                        .h(px(1.0))
                                        .bg(rgba(0xFFFFFF10u32))
                                        .mx(px(6.0))
                                        .my(px(1.0)),
                                )
                            } else {
                                None
                            })
                    })),
            )
            .child(
                // RIGHT: Vertical slider â€” track + vibrant WinUI 3 blue active fill bar + circular thumb
                div()
                    .relative()
                    .w(px(28.0))
                    .h(px(inner_ht))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, {
                        let v = view.clone();
                        move |event, win, cx| {
                            let click_y: f32 = event.position.y.into();
                            let win_h: f32 = win.viewport_size().height.into();
                            let track_top = win_h - 48.0 - dialog_ht + 16.0;
                            let rel_y = click_y - track_top;
                            let thumb_top = (rel_y - 8.0).clamp(0.0, thumb_travel);
                            let snapped_zoom = (1.0 - thumb_top / thumb_travel).clamp(0.0, 1.0);
                            v.update(cx, |this, cx| {
                                this.set_zoom_level(snapped_zoom, cx);
                                this.zoom_drag_start = Some((click_y, snapped_zoom));
                            });
                        }
                    })
                    .child(
                        // Pill track (6px wide, centered)
                        div()
                            .relative()
                            .w(px(6.0))
                            .h(px(track_h))
                            .bg(rgba(0xFFFFFF25u32))
                            .rounded(px(3.0))
                            .overflow_hidden()
                            .child(
                                // Vibrant solid blue active fill bar filling from bottom up
                                div()
                                    .absolute()
                                    .bottom_0()
                                    .left_0()
                                    .right_0()
                                    .h(px((clamped_zoom * thumb_travel + 8.0).min(track_h)))
                                    .rounded(px(3.0))
                                    .bg(rgb(0x0078D4)),
                            ),
                    )
                    .child(
                        // Circular accent thumb (16px) sitting directly over the track
                        div()
                            .absolute()
                            .top(px(thumb_pos_ratio * thumb_travel + 8.0))
                            .left(px(6.0))
                            .w(px(16.0))
                            .h(px(16.0))
                            .rounded(px(8.0))
                            .bg(rgb(0x0078D4))
                            .border(px(2.0))
                            .border_color(rgb(0xFFFFFF))
                            .shadow_md()
                            .cursor_pointer(),
                    ),
            )
    }

    /// Build toolbar customization dialog for managing toolbar buttons
    pub(super) fn build_toolbar_customization_dialog(view: Entity<crate::app::AppWindow>) -> impl IntoElement {
        // Use separate clones for each closure to avoid move errors
        let v_close1 = view.clone();
        let v_close2 = view.clone();
        let v_close3 = view.clone();
        let v_reset = view.clone();

        // Define available toolbar buttons
        let available_buttons = vec![
            ("New", "\u{E710}", true),
            ("Cut", "\u{E8C6}", true),
            ("Copy", "\u{E8C8}", true),
            ("Paste", "\u{E77F}", true),
            ("Delete", "\u{E74D}", true),
            ("Rename", "\u{E8AC}", true),
            ("Search", "\u{E721}", true),
            ("View Toggle", "\u{E8A9}", true),
            ("Sort", "\u{E8DE}", true),
            ("Select All", "\u{E8B3}", true),
        ];

        // Define shown buttons (current toolbar state)
        let shown_buttons = [("New", "\u{E710}"),
            ("Cut", "\u{E8C6}"),
            ("Copy", "\u{E8C8}"),
            ("Paste", "\u{E77F}"),
            ("View Toggle", "\u{E8A9}")];

        div()
            .flex_col()
            .gap(px(16.0))
            .w(px(450.0))
            // Header
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(AbsoluteLength::Pixels(px(18.0)))
                            .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                            .font_weight(FontWeight(600.0))
                            .child("Customize Toolbar"),
                    )
                    .child(
                        div()
                            .cursor_pointer()
                            .text_color(rgb(UiConstants::TEXT_MUTED_RGB))
                            .hover(|s| s.text_color(rgb(UiConstants::TEXT_PRIMARY_RGB)))
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                v_close1.update(cx, |this, cx| this.close_dialog(cx));
                            })
                            .child("\u{E8BB}"),
                    ),
            )
            // Description
            .child(
                div()
                    .text_size(AbsoluteLength::Pixels(px(13.0)))
                    .text_color(rgb(UiConstants::TEXT_SECONDARY_RGB))
                    .child("Drag items to reorder. Click to show or hide."),
            )
            // Current toolbar preview
            .child(
                div()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(AbsoluteLength::Pixels(px(12.0)))
                            .text_color(rgb(UiConstants::TEXT_MUTED_RGB))
                            .mb(px(4.0))
                            .child("CURRENT TOOLBAR"),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(4.0))
                            .p(px(8.0))
                            .bg(rgba(0xFFFFFF10u32))
                            .rounded(px(6.0))
                            .border(px(1.0))
                            .border_color(rgba(UiConstants::DIVIDER_RGBA))
                            .children(shown_buttons.iter().map(|(name, icon)| {
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .px(px(10.0))
                                    .py(px(6.0))
                                    .bg(rgba(0xFFFFFF15u32))
                                    .rounded(px(4.0))
                                    .text_color(rgb(UiConstants::ACCENT_COLOR_RGB))
                                    .child(*icon)
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                                            .child(*name),
                                    )
                            })),
                    ),
            )
            // Available buttons
            .child(
                div()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(AbsoluteLength::Pixels(px(12.0)))
                            .text_color(rgb(UiConstants::TEXT_MUTED_RGB))
                            .mb(px(4.0))
                            .child("AVAILABLE BUTTONS"),
                    )
                    .child(
                        div()
                            .flex_col()
                            .gap(px(2.0))
                            .p(px(4.0))
                            .bg(rgba(0xFFFFFF08u32))
                            .rounded(px(6.0))
                            .border(px(1.0))
                            .border_color(rgba(UiConstants::DIVIDER_RGBA))
                            .children(
                                available_buttons
                                    .iter()
                                    .filter(|(_, _, available)| *available)
                                    .map(|(name, icon, _)| {
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.0))
                                            .px(px(8.0))
                                            .py(px(6.0))
                                            .rounded(px(4.0))
                                            .hover(|s| s.bg(rgba(0xFFFFFF10u32)))
                                            .cursor_pointer()
                                            .text_size(px(14.0))
                                            .text_color(rgb(UiConstants::ACCENT_COLOR_RGB))
                                            .child(*icon)
                                            .child(
                                                div()
                                                    .text_size(px(13.0))
                                                    .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                                                    .child(*name),
                                            )
                                    }),
                            ),
                    ),
            )
            // Buttons
            .child(
                div()
                    .flex()
                    .justify_between()
                    .mt(px(8.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(rgb(UiConstants::ACCENT_COLOR_RGB))
                            .cursor_pointer()
                            .hover(|s| s.text_color(rgb(UiConstants::TEXT_PRIMARY_RGB)))
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                v_reset.update(cx, |this, cx| {
                                    // Reset toolbar to default
                                    this.close_dialog(cx);
                                });
                            })
                            .child("Reset to Defaults"),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(8.0))
                            .child(Self::build_button("Cancel", false, move |_, _, cx| {
                                v_close2.update(cx, |this, cx| this.close_dialog(cx));
                            }))
                            .child(Self::build_button("Done", true, move |_, _, cx| {
                                v_close3.update(cx, |this, cx| this.close_dialog(cx));
                            })),
                    ),
            )
    }

    /// Build reorder sidebar items dialog for managing sidebar item order
    pub(super) fn build_reorder_sidebar_items_dialog(view: Entity<crate::app::AppWindow>) -> impl IntoElement {
        // Use separate clones for each closure to avoid move errors
        let v_close1 = view.clone();
        let v_close2 = view.clone();
        let v_close3 = view.clone();
        let v_up = view.clone();
        let v_down = view.clone();
        let v_remove = view.clone();

        // Mock sidebar items for demonstration
        let items = [("Quick Access", "\u{E8B7}"),
            ("Desktop", "\u{E8FC}"),
            ("Documents", "\u{E8B5}"),
            ("Downloads", "\u{E896}"),
            ("Pictures", "\u{E91B}"),
            ("This PC", "\u{E8EE}")];

        div()
            .flex_col()
            .gap(px(16.0))
            .w(px(450.0))
            // Header
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(AbsoluteLength::Pixels(px(18.0)))
                            .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                            .font_weight(FontWeight(600.0))
                            .child("Reorder Sidebar Items"),
                    )
                    .child(
                        div()
                            .text_size(px(16.0))
                            .text_color(rgb(UiConstants::TEXT_MUTED_RGB))
                            .cursor_pointer()
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                v_close1.update(cx, |this, cx| this.close_dialog(cx));
                            })
                            .child("\u{E8BB}"),
                    ),
            )
            // Instructions
            .child(
                div()
                    .text_size(AbsoluteLength::Pixels(px(12.0)))
                    .text_color(rgb(UiConstants::TEXT_SECONDARY_RGB))
                    .child("Drag items to reorder or use the buttons below"),
            )
            // Items list
            .child(
                div()
                    .flex_col()
                    .gap(px(4.0))
                    .p(px(8.0))
                    .bg(rgba(0xFFFFFF0Au32))
                    .rounded(px(6.0))
                    .children(items.iter().enumerate().map(|(idx, (name, icon))| {
                        let is_first = idx == 0;
                        let is_last = idx == items.len() - 1;
                        let _item_idx = idx;
                        let v_up_clone = v_up.clone();
                        let v_down_clone = v_down.clone();
                        let v_remove_clone = v_remove.clone();
                        let _v_close_clone = v_close3.clone();

                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .px(px(8.0))
                            .py(px(6.0))
                            .rounded(px(4.0))
                            .hover(|s| s.bg(rgba(0xFFFFFF10u32)))
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .text_color(rgb(UiConstants::ACCENT_COLOR_RGB))
                                    .child(*icon),
                            )
                            .child(
                                div()
                                    .flex_grow(1.0)
                                    .text_size(AbsoluteLength::Pixels(px(14.0)))
                                    .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                                    .child(*name),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .px(px(6.0))
                                            .py(px(2.0))
                                            .text_size(px(12.0))
                                            .text_color(if is_first {
                                                rgb(UiConstants::TEXT_MUTED_RGB)
                                            } else {
                                                rgb(UiConstants::ACCENT_COLOR_RGB)
                                            })
                                            .cursor_pointer()
                                            .hover(|s| {
                                                if !is_first {
                                                    s.text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                                                } else {
                                                    s
                                                }
                                            })
                                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                                if !is_first {
                                                    v_up_clone.update(cx, |this, cx| {
                                                        // Reorder logic would go here
                                                        this.close_dialog(cx);
                                                    });
                                                }
                                            })
                                            .child("\u{E70E}"), // Up arrow
                                    )
                                    .child(
                                        div()
                                            .px(px(6.0))
                                            .py(px(2.0))
                                            .text_size(px(12.0))
                                            .text_color(if is_last {
                                                rgb(UiConstants::TEXT_MUTED_RGB)
                                            } else {
                                                rgb(UiConstants::ACCENT_COLOR_RGB)
                                            })
                                            .cursor_pointer()
                                            .hover(|s| {
                                                if !is_last {
                                                    s.text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                                                } else {
                                                    s
                                                }
                                            })
                                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                                if !is_last {
                                                    v_down_clone.update(cx, |this, cx| {
                                                        // Reorder logic would go here
                                                        this.close_dialog(cx);
                                                    });
                                                }
                                            })
                                            .child("\u{E70D}"), // Down arrow
                                    )
                                    .child(
                                        div()
                                            .px(px(6.0))
                                            .py(px(2.0))
                                            .text_size(px(12.0))
                                            .text_color(rgb(UiConstants::TEXT_MUTED_RGB))
                                            .cursor_pointer()
                                            .hover(|s| s.text_color(rgb(0xFF9999)))
                                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                                v_remove_clone.update(cx, |this, cx| {
                                                    // Remove from sidebar logic would go here
                                                    this.close_dialog(cx);
                                                });
                                            })
                                            .child("\u{E74D}"), // Remove icon
                                    ),
                            )
                    })),
            )
            // Buttons
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.0))
                    .child(Self::build_button("Cancel", false, move |_, _, cx| {
                        v_close2.update(cx, |this, cx| this.close_dialog(cx));
                    }))
                    .child(Self::build_button("Done", true, move |_, _, cx| {
                        v_close3.update(cx, |this, cx| this.close_dialog(cx));
                    })),
            )
    }

    // â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•
    // BUILD: Custom Properties Dialog (Compatibility, Signatures tabs)
    // â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•

    // â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•
    // BUILD: Restore Crashed Session Dialog
    // â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•
    pub(super) fn build_restore_crashed_session_dialog(
        crash_count: u32,
        last_path: &str,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        
        let v_restore = view.clone();
        let v_new = view.clone();

        div()
            .flex_col()
            .w(px(460.0))
            .gap(px(16.0))
            // Title
            .child(
                div()
                    .text_size(px(18.0))
                    .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                    .font_weight(FontWeight(600.0))
                    .child("Session Crashed"),
            )
            // Message
            .child(
                div()
                    .text_size(px(13.0))
                    .text_color(rgb(UiConstants::TEXT_SECONDARY_RGB))
                    .child(format!(
                        "The previous session did not close properly (crash count: {}). \
                         You can restore your previous location or start fresh.",
                        crash_count
                    )),
            )
            // Last path info
            .child(
                div()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(rgb(UiConstants::TEXT_MUTED_RGB))
                            .child("Last location:"),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                            .child(if last_path.is_empty() {
                                "None".to_string()
                            } else {
                                last_path.to_string()
                            }),
                    ),
            )
            // Buttons
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.0))
                    .child(Self::build_button("Start Fresh", false, move |_, _, cx| {
                        v_new.update(cx, |this, cx| {
                            this.close_dialog(cx);
                            cx.notify();
                        });
                    }))
                    .child(Self::build_button("Restore", true, move |_, _, cx| {
                        v_restore.update(cx, |this, cx| {
                            this.close_dialog(cx);
                            // Navigate to last path if available
                            let path_str = {
                                let session = &this.state.session_service;
                                session.last_path().to_string()
                            };
                            if !path_str.is_empty() {
                                let path = crate::core::path_util::FilesPath::new(&path_str);
                                this.navigate(path, cx);
                            }
                            cx.notify();
                        });
                    })),
            )
    }

    // â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€ Helper: Checkbox â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

    // â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•
    // BUILD: Clone Repository Dialog
    // â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•
    pub(super) fn build_clone_repo_dialog(
        state: &crate::ui::dialog_services::clone_repo_dialog::CloneRepoState,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        let v_cancel = view.clone();
        let v_clone = view.clone();

        div()
            .flex_col()
            .gap(px(16.0))
            .child(
                div()
                    .text_size(AbsoluteLength::Pixels(px(18.0)))
                    .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                    .font_weight(FontWeight(600.0))
                    .child("Clone Repository"),
            )
            .child(
                div()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(rgb(UiConstants::TEXT_SECONDARY_RGB))
                            .child("Repository URL:"),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(32.0))
                            .bg(rgba(0xFFFFFF10u32))
                            .border(px(1.0))
                            .border_color(rgba(UiConstants::STROKE_RGBA))
                            .rounded(px(4.0))
                            .px(px(8.0))
                            .flex()
                            .items_center()
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                                    .child(if state.url.is_empty() {
                                        "https://github.com/user/repo.git ...".to_string()
                                    } else {
                                        state.url.clone()
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(rgb(UiConstants::TEXT_SECONDARY_RGB))
                            .child("Destination:"),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(32.0))
                            .bg(rgba(0xFFFFFF10u32))
                            .border(px(1.0))
                            .border_color(rgba(UiConstants::STROKE_RGBA))
                            .rounded(px(4.0))
                            .px(px(8.0))
                            .flex()
                            .items_center()
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .text_color(match state.validate_destination() {
                                        Ok(_) => rgb(UiConstants::TEXT_PRIMARY_RGB),
                                        Err(_) => rgb(UiConstants::TEXT_SECONDARY_RGB),
                                    })
                                    .child(if state.destination_path.as_os_str().is_empty() {
                                        "Choose destination folder...".to_string()
                                    } else {
                                        state.destination_path.to_string_lossy().to_string()
                                    }),
                            ),
                    ),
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
                    .child(Self::build_button("Clone", true, move |_, _, cx| {
                        v_clone.update(cx, |this, cx| {
                            // Trigger clone action
                            this.git_clone(cx);
                        });
                    })),
            )
    }

    // â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•
    // BUILD: Conflict Resolution Dialog
    // â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•â•
    pub(super) fn build_conflict_dialog(
        state: &crate::ui::dialog_services::conflict_dialog::ConflictDialogState,
        loc: &crate::localization::localization::LocalizationManager,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        let tr = |k: &str, fallback: &str| {
            let s = loc.t_ref(k);
            if s == k { fallback.to_string() } else { s }
        };
        let lbl_title = tr("dialog_conflict_title", "File Conflict");
        let lbl_replace = tr("dialog_replace", "Replace");
        let lbl_skip = tr("dialog_skip", "Skip");
        let lbl_rename = tr("dialog_rename", "Rename");
        let lbl_apply_all = tr("dialog_apply_all", "Apply to all conflicts");
        let lbl_cancel = tr("cancel", "Cancel");
        let v_replace = view.clone();
        let v_skip = view.clone();
        let v_rename = view.clone();
        let v_toggle = view.clone();
        let v_cancel = view.clone();

        use crate::ui::dialog_services::conflict_dialog::ConflictResolution;

        div()
            .flex_col()
            .w(px(520.0))
            .bg(rgb(0x202020))
            .rounded(px(8.0))
            .border(px(1.0))
            .border_color(rgba(UiConstants::DIVIDER_RGBA))
            .p(px(16.0))
            .gap(px(12.0))
            // Title
            .child(
                div()
                    .text_size(px(18.0))
                    .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                    .font_weight(FontWeight(600.0))
                    .child(lbl_title),
            )
            .child(
                div()
                    .text_size(px(13.0))
                    .text_color(rgb(UiConstants::TEXT_SECONDARY_RGB))
                    .child("This destination already has a file with the same name."),
            )
            // Side-by-side file info cards
            .child(
                div()
                    .flex()
                    .gap(px(12.0))
                    .child(Self::build_file_info_card(
                        "Source",
                        state.source_filename(),
                        state.source_size,
                        &state.source_modified,
                        state.source_created.as_deref(),
                    ))
                    .child(Self::build_file_info_card(
                        "Destination",
                        state.dest_filename(),
                        state.dest_size,
                        &state.dest_modified,
                        state.dest_created.as_deref(),
                    )),
            )
            // Action buttons
            .child(
                div()
                    .flex()
                    .gap(px(8.0))
                    .child(Self::build_button(&lbl_replace, true, move |_, _, cx| {
                        v_replace.update(cx, |this, cx| {
                            this.resolve_active_conflict(ConflictResolution::Replace, cx);
                        });
                    }))
                    .child(Self::build_button(&lbl_skip, false, move |_, _, cx| {
                        v_skip.update(cx, |this, cx| {
                            this.resolve_active_conflict(ConflictResolution::Skip, cx);
                        });
                    }))
                    .child(Self::build_button(&lbl_rename, false, move |_, _, cx| {
                        v_rename.update(cx, |this, cx| {
                            this.resolve_active_conflict(ConflictResolution::Rename, cx);
                        });
                    })),
            )
            // "Apply to all" checkbox
            .child(Self::properties_checkbox(
                &lbl_apply_all,
                state.apply_to_all,
                {
                    let v = v_toggle.clone();
                    move |_, _, cx| {
                        v.update(cx, |this, cx| {
                            if let Some(crate::ui::components::dialogs::DialogType::Conflict {
                                ref mut state,
                            }) = this.state.active_dialog
                            {
                                state.toggle_apply_to_all();
                                cx.notify();
                            }
                        });
                    }
                },
            ))
            // Cancel button
            .child(
                div()
                    .flex()
                    .justify_end()
                    .mt(px(4.0))
                    .child(Self::build_button(&lbl_cancel, false, move |_, _, cx| {
                        v_cancel.update(cx, |this, cx| this.cancel_active_conflict(cx));
                    })),
            )
    }

    pub(super) fn build_confirm_delete_dialog(
        paths: &[std::path::PathBuf],
        permanent: bool,
        loc: &crate::localization::localization::LocalizationManager,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        let count = paths.len();
        let count_s = count.to_string();
        let tr = |k: &str, fallback: &str| {
            let s = loc.t_ref(k);
            if s == k { fallback.to_string() } else { s }
        };
        let title = if permanent {
            tr("dialog_confirm_delete_permanent_title", "Delete Permanently")
        } else {
            tr("dialog_confirm_delete_title", "Delete Confirmation")
        };
        let body = if permanent {
            let s = loc.t_ref_with_args("dialog_confirm_delete_permanent_body", &[("count", &count_s)]);
            if s == "dialog_confirm_delete_permanent_body" {
                format!("Are you sure you want to permanently delete {count} item(s)? This cannot be undone.")
            } else {
                s
            }
        } else {
            let s = loc.t_ref_with_args("dialog_confirm_delete_body", &[("count", &count_s)]);
            if s == "dialog_confirm_delete_body" {
                format!("Are you sure you want to move {count} item(s) to the Recycle Bin?")
            } else {
                s
            }
        };
        let cancel_lbl = tr("cancel", "Cancel");
        let confirm_lbl = if permanent {
            tr("dialog_confirm_delete_permanent_title", "Delete Permanently")
        } else {
            tr("dialog_delete", "Delete")
        };
        let paths_confirm = paths.to_vec();
        let v_confirm = view.clone();
        let v_cancel = view.clone();
        div()
            .flex()
            .flex_col()
            .p(px(20.0))
            .gap(px(14.0))
            .child(
                div()
                    .text_size(px(16.0))
                    .font_weight(FontWeight(600.0))
                    .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                    .child(title),
            )
            .child(
                div()
                    .text_size(px(13.0))
                    .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                    .child(body),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .justify_end()
                    .gap(px(8.0))
                    .child(Self::build_button(&cancel_lbl, false, move |_, _, cx| {
                        v_cancel.update(cx, |this, cx| this.close_dialog(cx));
                    }))
                    .child(Self::build_button(
                        &confirm_lbl,
                        true,
                        move |_, _, cx| {
                            let target_paths = paths_confirm.clone();
                            v_confirm.update(cx, |this, cx| {
                                this.close_dialog(cx);
                                this.execute_delete_paths(target_paths, permanent, cx);
                            });
                        },
                    )),
            )
    }

    pub(super) fn build_file_diff_dialog(
        left_path: &std::path::Path,
        right_path: &std::path::Path,
        result: Option<&files_core::file_diff::DiffResult>,
        error: Option<&str>,
        loading: bool,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        let left_name = left_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| left_path.to_string_lossy().into_owned());
        let right_name = right_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| right_path.to_string_lossy().into_owned());
        let v_close = view.clone();
        let v_close_btn = view.clone();

        let summary = if let Some(res) = result {
            format!(
                "+{} added  •  -{} removed  •  ~{} modified",
                res.added, res.removed, res.modified
            )
        } else if loading {
            "Comparing files…".to_string()
        } else {
            String::new()
        };

        let mut body = div()
            .id("file-diff-scroll")
            .flex()
            .flex_col()
            .w_full()
            .max_h(px(460.0))
            .overflow_y_scroll()
            .bg(rgba(0x141414C8u32))
            .border_1()
            .border_color(rgba(UiConstants::CARD_STROKE_RGBA))
            .rounded(px(6.0));

        if loading {
            body = body.child(
                div()
                    .p(px(16.0))
                    .text_size(px(12.5))
                    .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                    .child("Loading diff…"),
            );
        } else if let Some(err) = error {
            body = body.child(
                div()
                    .p(px(16.0))
                    .text_size(px(12.5))
                    .text_color(rgb(0xFF99A4))
                    .child(err.to_string()),
            );
        } else if let Some(res) = result {
            use files_core::file_diff::DiffKind;
            for row in res.rows.iter().take(500) {
                let (bg_rgba, badge_color) = match row.kind {
                    DiffKind::Equal => (0x00000000u32, 0x8A8A8AFFu32),
                    DiffKind::Added => (0x1B3B2499u32, 0x6CCB5FFFu32),
                    DiffKind::Removed => (0x44272699u32, 0xFF99A4FFu32),
                    DiffKind::Modified => (0x43351999u32, 0xFCE100FFu32),
                };
                let ln_l = row
                    .left_line
                    .map(|n| format!("{n:>4}"))
                    .unwrap_or_else(|| "    ".to_string());
                let ln_r = row
                    .right_line
                    .map(|n| format!("{n:>4}"))
                    .unwrap_or_else(|| "    ".to_string());
                body = body.child(
                    div()
                        .flex()
                        .flex_row()
                        .w_full()
                        .bg(rgba(bg_rgba))
                        .px(px(6.0))
                        .py(px(1.5))
                        .gap(px(8.0))
                        .font_family("Consolas")
                        .text_size(px(11.5))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .flex()
                                .flex_row()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .w(px(34.0))
                                        .text_color(rgba(badge_color))
                                        .child(ln_l),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                                        .child(row.left_text.clone()),
                                ),
                        )
                        .child(div().w(px(1.0)).bg(rgba(0xFFFFFF14u32)))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .flex()
                                .flex_row()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .w(px(34.0))
                                        .text_color(rgba(badge_color))
                                        .child(ln_r),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                                        .child(row.right_text.clone()),
                                ),
                        ),
                );
            }
            if res.rows.len() > 500 || res.truncated {
                body = body.child(
                    div()
                        .p(px(8.0))
                        .text_size(px(11.5))
                        .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                        .child("Output truncated to first 500 diff rows."),
                );
            }
        }

        div()
            .flex()
            .flex_col()
            .p(px(16.0))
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
                                    .text_size(px(15.0))
                                    .font_weight(FontWeight(600.0))
                                    .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                                    .child(format!("Compare: {left_name}  ↔  {right_name}")),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                                    .child(summary),
                            ),
                    )
                    .child(
                        div()
                            .id("file-diff-close-x")
                            .cursor_pointer()
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(4.0))
                            .hover(|s| s.bg(rgba(0xFFFFFF18u32)))
                            .font_family(UiConstants::FONT_ICONS)
                            .text_size(px(11.0))
                            .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                v_close.update(cx, |this, cx| this.close_dialog(cx));
                            })
                            .child("\u{E711}"),
                    ),
            )
            .child(body)
            .child(
                div()
                    .flex()
                    .justify_end()
                    .child(Self::build_button("Close", true, move |_, _, cx| {
                        v_close_btn.update(cx, |this, cx| this.close_dialog(cx));
                    })),
            )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn build_folder_sync_dialog(
        left_dir: &std::path::Path,
        right_dir: &std::path::Path,
        report: Option<&files_core::folder_sync::FolderDiffReport>,
        summary: Option<&files_core::folder_sync::SyncExecutionSummary>,
        error: Option<&str>,
        loading: bool,
        syncing: bool,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        use files_core::folder_sync::{SyncDirection, SyncEntryStatus};

        let v_close = view.clone();
        let v_close_btn = view.clone();
        let v_lr = view.clone();
        let v_rl = view.clone();
        let v_tw = view.clone();
        let v_dry = view.clone();

        let body = if loading {
            div()
                .py(px(40.0))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.0))
                .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                .child("Comparing folders recursively...")
                .into_any_element()
        } else if let Some(err) = error {
            div()
                .py(px(28.0))
                .px(px(12.0))
                .text_size(px(13.0))
                .text_color(rgb(0xFF99A4))
                .child(err.to_string())
                .into_any_element()
        } else if let Some(rep) = report {
            let max_display = 200usize;
            let mut rows = Vec::with_capacity(rep.entries.len().min(max_display));
            for entry in rep.entries.iter().take(max_display) {
                let (badge_bg, badge_fg) = match entry.status {
                    SyncEntryStatus::OnlyLeft => (0x0E749044u32, 0x38BDF8u32),
                    SyncEntryStatus::OnlyRight => (0x7C3AED44u32, 0xC4B5FDu32),
                    SyncEntryStatus::NewerLeft => (0x05966944u32, 0x34D399u32),
                    SyncEntryStatus::NewerRight => (0xD9770644u32, 0xFBBF24u32),
                    SyncEntryStatus::SizeDiffers => (0xDC262644u32, 0xFCA5A5u32),
                    SyncEntryStatus::Identical => (0xFFFFFF12u32, 0xA0A0A0u32),
                };
                rows.push(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .px(px(10.0))
                        .py(px(5.0))
                        .border_b(px(1.0))
                        .border_color(rgba(0xFFFFFF0Cu32))
                        .child(
                            div()
                                .w(px(110.0))
                                .flex_shrink_0()
                                .px(px(6.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .bg(rgba(badge_bg))
                                .text_size(px(10.5))
                                .text_color(rgb(badge_fg))
                                .child(entry.status.label()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .truncate()
                                .text_size(px(12.0))
                                .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                                .child(entry.rel_path.clone()),
                        ),
                );
            }

            let summary_line = summary.map(|s| {
                format!(
                    "Last sync: {} copied, {} updated, {} skipped, {} error(s)",
                    s.copied,
                    s.updated,
                    s.skipped,
                    s.errors.len()
                )
            });

            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(14.0))
                        .text_size(px(12.0))
                        .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                        .child(format!("Only Left: {}", rep.only_left))
                        .child(format!("Only Right: {}", rep.only_right))
                        .child(format!("Newer Left: {}", rep.newer_left))
                        .child(format!("Newer Right: {}", rep.newer_right))
                        .child(format!("Size Diff: {}", rep.size_differs))
                        .child(format!("Identical: {}", rep.identical)),
                )
                .children(summary_line.map(|txt| {
                    div()
                        .text_size(px(12.0))
                        .text_color(rgb(0x6CCB5F))
                        .child(txt)
                }))
                .child(
                    div()
                        .max_h(px(340.0))
                        .overflow_hidden()
                        .border(px(1.0))
                        .border_color(rgba(UiConstants::CARD_STROKE_RGBA))
                        .rounded(px(6.0))
                        .bg(rgba(0x00000024u32))
                        .flex()
                        .flex_col()
                        .children(rows),
                )
                .into_any_element()
        } else {
            div().into_any_element()
        };

        div()
            .flex()
            .flex_col()
            .p(px(20.0))
            .gap(px(14.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(16.0))
                                    .font_weight(FontWeight(600.0))
                                    .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                                    .child("Compare & Sync Folders"),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                                    .child(format!(
                                        "L: {}  ⇄  R: {}",
                                        left_dir.display(),
                                        right_dir.display()
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .w(px(28.0))
                            .h(px(28.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgba(UiConstants::BG_ITEM_HOVER_RGBA)))
                            .font_family(UiConstants::FONT_ICONS)
                            .text_size(px(12.0))
                            .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                v_close.update(cx, |this, cx| this.close_dialog(cx));
                            })
                            .child("\u{E711}"),
                    ),
            )
            .child(body)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.0))
                    .child(Self::build_button(
                        "Preview (Dry Run)",
                        false,
                        move |_, _, cx| {
                            v_dry.update(cx, |this, cx| {
                                this.preview_folder_sync(SyncDirection::TwoWayNewest, cx);
                            });
                        },
                    ))
                    .child(Self::build_button(
                        if syncing { "Syncing..." } else { "Mirror L → R" },
                        false,
                        move |_, _, cx| {
                            v_lr.update(cx, |this, cx| {
                                this.run_folder_sync(SyncDirection::MirrorLeftToRight, cx);
                            });
                        },
                    ))
                    .child(Self::build_button(
                        if syncing { "Syncing..." } else { "Mirror R → L" },
                        false,
                        move |_, _, cx| {
                            v_rl.update(cx, |this, cx| {
                                this.run_folder_sync(SyncDirection::MirrorRightToLeft, cx);
                            });
                        },
                    ))
                    .child(Self::build_button(
                        if syncing { "Syncing..." } else { "Two-Way Sync" },
                        true,
                        move |_, _, cx| {
                            v_tw.update(cx, |this, cx| {
                                this.run_folder_sync(SyncDirection::TwoWayNewest, cx);
                            });
                        },
                    ))
                    .child(Self::build_button("Close", false, move |_, _, cx| {
                        v_close_btn.update(cx, |this, cx| this.close_dialog(cx));
                    })),
            )
    }

    pub(super) fn build_connect_remote_dialog(
        input: &crate::ui::components::text_input::TextInputState,
        bookmarks: &[crate::config::config::RemoteBookmark],
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        let v_cancel = view.clone();
        let v_connect = view.clone();
        let v_pin = view.clone();
        let v_save = view.clone();
        let uri_preview = input.text.clone();
        let uri_pin = input.text.clone();
        let uri_connect = input.text.clone();
        let uri_save = input.text.clone();

        let bookmark_rows: Vec<AnyElement> = bookmarks
            .iter()
            .take(6)
            .map(|bm| {
                let v_bm_conn = view.clone();
                let v_bm_del = view.clone();
                let bm_uri_c = bm.uri.clone();
                let bm_uri_d = bm.uri.clone();
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .px(px(8.0))
                    .py(px(5.0))
                    .rounded(px(4.0))
                    .bg(rgba(0xFFFFFF0Cu32))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .truncate()
                            .text_size(px(12.0))
                            .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                            .child(format!("{} — {}", bm.name, bm.uri)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .child(Self::build_button("Connect", false, move |_, _, cx| {
                                let u = bm_uri_c.clone();
                                v_bm_conn.update(cx, |this, cx| {
                                    this.confirm_connect_remote(u, false, cx);
                                });
                            }))
                            .child(Self::build_button("×", false, move |_, _, cx| {
                                let u = bm_uri_d.clone();
                                v_bm_del.update(cx, |this, cx| {
                                    this.delete_remote_bookmark(u, cx);
                                });
                            })),
                    )
                    .into_any_element()
            })
            .collect();

        div()
            .flex()
            .flex_col()
            .p(px(20.0))
            .gap(px(12.0))
            .child(
                div()
                    .text_size(px(16.0))
                    .font_weight(FontWeight(600.0))
                    .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                    .child("Connect to Remote Server / Bucket"),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                    .child("Enter s3://bucket, rclone://remote/path, sftp://user@host/path, ftp://host, webdavs://host/dav, or \\\\server\\share"),
            )
            .child(
                div()
                    .w_full()
                    .px(px(10.0))
                    .py(px(8.0))
                    .rounded(px(6.0))
                    .bg(rgba(0x161616E0u32))
                    .border(px(1.0))
                    .border_color(rgba(UiConstants::ACCENT_RGBA))
                    .text_size(px(13.0))
                    .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                    .child(if uri_preview.is_empty() {
                        "rclone://gdrive/".to_string()
                    } else {
                        uri_preview
                    }),
            )
            .children(if !bookmark_rows.is_empty() {
                vec![div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_weight(FontWeight(600.0))
                            .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                            .child("Saved Bookmarks"),
                    )
                    .children(bookmark_rows)]
            } else {
                vec![]
            })
            .child(
                div()
                    .flex()
                    .flex_row()
                    .justify_end()
                    .gap(px(8.0))
                    .child(Self::build_button("Cancel", false, move |_, _, cx| {
                        v_cancel.update(cx, |this, cx| this.close_dialog(cx));
                    }))
                    .child(Self::build_button("Save Bookmark", false, move |_, _, cx| {
                        let raw = uri_save.clone();
                        if !raw.trim().is_empty() {
                            v_save.update(cx, |this, cx| {
                                this.save_remote_bookmark(raw.trim().to_string(), raw, None, None, cx);
                            });
                        }
                    }))
                    .child(Self::build_button("Connect & Pin", false, move |_, _, cx| {
                        let raw = uri_pin.clone();
                        v_pin.update(cx, |this, cx| {
                            this.confirm_connect_remote(raw, true, cx);
                        });
                    }))
                    .child(Self::build_button("Connect", true, move |_, _, cx| {
                        let raw = uri_connect.clone();
                        v_connect.update(cx, |this, cx| {
                            this.confirm_connect_remote(raw, false, cx);
                        });
                    })),
            )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn build_lan_share_dialog(
        file_path: Option<&std::path::Path>,
        peer_input: &crate::ui::components::text_input::TextInputState,
        pin_input: &crate::ui::components::text_input::TextInputState,
        active_field: u8,
        listen_port: Option<u16>,
        listen_pin: Option<&str>,
        status: Option<&str>,
        busy: bool,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        let v_close = view.clone();
        let v_send = view.clone();
        let v_recv = view.clone();
        let v_peer_foc = view.clone();
        let v_pin_foc = view.clone();
        let file_label = file_path
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "None selected".to_string());

        div()
            .flex()
            .flex_col()
            .p(px(20.0))
            .gap(px(12.0))
            .child(
                div()
                    .text_size(px(16.0))
                    .font_weight(FontWeight(600.0))
                    .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                    .child("LAN P2P Drop Share"),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                    .child(format!("File to send: {file_label}")),
            )
            .child(
                div()
                    .w_full()
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(6.0))
                    .bg(rgba(0x161616E0u32))
                    .border(px(1.0))
                    .border_color(if active_field == 0 {
                        rgba(UiConstants::ACCENT_RGBA)
                    } else {
                        rgba(UiConstants::CARD_STROKE_RGBA)
                    })
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        v_peer_foc.update(cx, |this, cx| {
                            if let Some(DialogType::LanShare {
                                ref mut active_field, ..
                            }) = this.state.active_dialog
                            {
                                *active_field = 0;
                                cx.notify();
                            }
                        });
                    })
                    .text_size(px(12.5))
                    .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                    .child(if peer_input.text.is_empty() {
                        "Peer address (e.g. 192.168.1.42:54321)".to_string()
                    } else {
                        peer_input.text.clone()
                    }),
            )
            .child(
                div()
                    .w_full()
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(6.0))
                    .bg(rgba(0x161616E0u32))
                    .border(px(1.0))
                    .border_color(if active_field == 1 {
                        rgba(UiConstants::ACCENT_RGBA)
                    } else {
                        rgba(UiConstants::CARD_STROKE_RGBA)
                    })
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        v_pin_foc.update(cx, |this, cx| {
                            if let Some(DialogType::LanShare {
                                ref mut active_field, ..
                            }) = this.state.active_dialog
                            {
                                *active_field = 1;
                                cx.notify();
                            }
                        });
                    })
                    .text_size(px(12.5))
                    .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                    .child(if pin_input.text.is_empty() {
                        "6-digit pairing PIN".to_string()
                    } else {
                        pin_input.text.clone()
                    }),
            )
            .children(listen_port.map(|port| {
                div()
                    .px(px(10.0))
                    .py(px(8.0))
                    .rounded(px(6.0))
                    .bg(rgba(0x05966933u32))
                    .text_size(px(12.0))
                    .text_color(rgb(0x34D399))
                    .child(format!(
                        "Listening on port {port} — Pairing PIN: {}",
                        listen_pin.unwrap_or("------")
                    ))
            }))
            .children(status.map(|s| {
                div()
                    .text_size(px(12.0))
                    .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                    .child(s.to_string())
            }))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .justify_end()
                    .gap(px(8.0))
                    .child(Self::build_button("Close", false, move |_, _, cx| {
                        v_close.update(cx, |this, cx| this.close_dialog(cx));
                    }))
                    .child(Self::build_button(
                        if busy { "Listening..." } else { "Start Receiving" },
                        false,
                        move |_, _, cx| {
                            v_recv.update(cx, |this, cx| {
                                this.start_lan_drop_receiver_action(cx);
                            });
                        },
                    ))
                    .child(Self::build_button(
                        if busy { "Sending..." } else { "Send File" },
                        true,
                        move |_, _, cx| {
                            v_send.update(cx, |this, cx| {
                                this.send_lan_drop_action(cx);
                            });
                        },
                    )),
            )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn build_rename_conflict_dialog(
        pane_focus: crate::core::navigation_manager::PaneFocus,
        item_index: usize,
        old_path: &std::path::Path,
        old_name: &str,
        new_path: &std::path::Path,
        new_name: &str,
        suggested_name: &str,
        source_size: u64,
        source_modified: &str,
        source_is_dir: bool,
        existing_size: u64,
        existing_modified: &str,
        existing_is_dir: bool,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        let v_close = view.clone();
        let v_cancel = view.clone();
        let v_edit = view.clone();
        let v_keep_both = view.clone();
        let v_replace = view.clone();

        let type_mismatch = source_is_dir != existing_is_dir;
        let old_p1 = old_path.to_path_buf();
        let new_p1 = new_path.to_path_buf();
        let new_n_edit = new_name.to_string();

        let old_p2 = old_path.to_path_buf();
        let sugg_p = new_path
            .parent()
            .unwrap_or_else(|| std::path::Path::new("."))
            .join(suggested_name);
        let sugg_n = suggested_name.to_string();

        let old_p3 = old_path.to_path_buf();
        let new_p3 = new_path.to_path_buf();
        let new_n3 = new_name.to_string();

        let info_card = |heading: &'static str,
                         badge_color: u32,
                         name: &str,
                         is_dir: bool,
                         size: u64,
                         modified: &str| {
            let size_text = if is_dir {
                "Folder".to_string()
            } else {
                crate::ui::components::status_bar::format_size(size)
            };
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .gap(px(6.0))
                .p(px(12.0))
                .rounded(px(6.0))
                .bg(rgb(0x1E1E1E))
                .border_1()
                .border_color(rgba(0xFFFFFF16u32))
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_weight(FontWeight(600.0))
                        .text_color(rgb(badge_color))
                        .child(heading),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .font_family(UiConstants::FONT_ICONS)
                                .text_size(px(14.0))
                                .text_color(if is_dir {
                                    rgb(0xF5C242)
                                } else {
                                    rgb(0x9CDCFE)
                                })
                                .child(if is_dir { "\u{E8B7}" } else { "\u{E7C3}" }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .text_size(px(13.0))
                                .font_weight(FontWeight(600.0))
                                .text_color(rgb(0xFFFFFF))
                                .truncate()
                                .child(name.to_string()),
                        ),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(rgb(0xB4B4B4))
                        .child(format!("Size: {}", size_text)),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(rgb(0xB4B4B4))
                        .truncate()
                        .child(format!("Modified: {}", modified)),
                )
        };

        div()
            .flex()
            .flex_col()
            .w(px(540.0))
            .bg(rgb(0x1F1F1F))
            .rounded(px(8.0))
            .overflow_hidden()
            // Header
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
                                    .text_color(rgb(0xFCE100))
                                    .child("\u{E7BA}"),
                            )
                            .child(
                                div()
                                    .text_size(px(15.0))
                                    .font_weight(FontWeight(600.0))
                                    .text_color(rgb(0xFFFFFF))
                                    .child("Rename Conflict"),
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
            // Body (#272727)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .p(px(18.0))
                    .gap(px(12.0))
                    .bg(rgb(0x272727))
                    .border_t(px(1.0))
                    .border_color(rgba(0xFFFFFF12u32))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(rgb(0xE8E8E8))
                            .child(format!(
                                "There is already {} named \"{}\" in this folder.",
                                if existing_is_dir { "a folder" } else { "a file" },
                                new_name
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(10.0))
                            .child(info_card(
                                "Item being renamed",
                                0x4CC2FF,
                                old_name,
                                source_is_dir,
                                source_size,
                                source_modified,
                            ))
                            .child(info_card(
                                "Existing item",
                                0xFCE100,
                                new_name,
                                existing_is_dir,
                                existing_size,
                                existing_modified,
                            )),
                    )
                    .children(if type_mismatch {
                        Some(
                            div()
                                .p(px(8.0))
                                .rounded(px(5.0))
                                .bg(rgba(0xFCE1001Eu32))
                                .border_1()
                                .border_color(rgba(0xFCE10055u32))
                                .text_size(px(12.0))
                                .text_color(rgb(0xFFE97F))
                                .child("Cannot replace directly because one item is a folder and the other is a file. Choose Keep Both or edit the name."),
                        )
                    } else {
                        Some(
                            div()
                                .text_size(px(11.5))
                                .text_color(rgb(0xA6A6A6))
                                .child("If you choose Replace, the existing item will be moved to the Recycle Bin before renaming."),
                        )
                    }),
            )
            // Footer buttons (#212121)
            .child(
                div()
                    .min_h(px(56.0))
                    .px(px(18.0))
                    .py(px(10.0))
                    .bg(rgb(0x212121))
                    .border_t(px(1.0))
                    .border_color(rgba(0xFFFFFF12u32))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(Self::build_button("Cancel", false, move |_, _, cx| {
                        v_cancel.update(cx, |this, cx| this.close_dialog(cx));
                    }))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(Self::build_button("Edit Name", false, move |_, _, cx| {
                                let name_clone = new_n_edit.clone();
                                v_edit.update(cx, |this, cx| {
                                    this.close_dialog(cx);
                                    this.reopen_rename_with_text(
                                        pane_focus,
                                        item_index,
                                        name_clone,
                                        cx,
                                    );
                                });
                            }))
                            .child(Self::build_button(
                                &format!("Keep Both ({})", suggested_name),
                                true,
                                move |_, _, cx| {
                                    let op = old_p2.clone();
                                    let sp = sugg_p.clone();
                                    let sn = sugg_n.clone();
                                    v_keep_both.update(cx, |this, cx| {
                                        this.close_dialog(cx);
                                        this.apply_resolved_rename(
                                            pane_focus,
                                            item_index,
                                            op,
                                            sp,
                                            sn,
                                            false,
                                            cx,
                                        );
                                    });
                                },
                            ))
                            .children(if !type_mismatch {
                                Some(
                                    div()
                                        .min_w(px(88.0))
                                        .h(px(32.0))
                                        .px(px(14.0))
                                        .rounded(px(4.0))
                                        .bg(rgb(0xC42B1C))
                                        .hover(|s| s.bg(rgb(0xD83B2C)))
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight(500.0))
                                        .text_color(rgb(0xFFFFFF))
                                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                            let op = old_p3.clone();
                                            let np = new_p3.clone();
                                            let nn = new_n3.clone();
                                            v_replace.update(cx, |this, cx| {
                                                this.close_dialog(cx);
                                                this.apply_resolved_rename(
                                                    pane_focus,
                                                    item_index,
                                                    op,
                                                    np,
                                                    nn,
                                                    true,
                                                    cx,
                                                );
                                            });
                                        })
                                        .child("Replace"),
                                )
                            } else {
                                let _ = (&old_p1, &new_p1);
                                None
                            }),
                    ),
            )
    }

    /// Build a file info card for conflict dialog (source or destination)
    pub(super) fn build_file_info_card(
        label: &str,
        filename: &str,
        size: u64,
        modified: &str,
        created: Option<&str>,
    ) -> impl IntoElement {
        div()
            .flex_col()
            .flex_grow(1.0)
            .p(px(12.0))
            .bg(rgba(0xFFFFFF10u32))
            .border(px(1.0))
            .border_color(rgba(UiConstants::STROKE_RGBA))
            .rounded(px(6.0))
            .gap(px(6.0))
            .child(
                div()
                    .text_size(px(14.0))
                    .text_color(rgb(UiConstants::ACCENT_COLOR_RGB))
                    .font_weight(FontWeight(600.0))
                    .child(label.to_string()),
            )
            .child(
                div()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(rgb(UiConstants::TEXT_MUTED_RGB))
                            .child("Name:"),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                            .child(filename.to_string()),
                    )
                    .child(
                        div()
                            .mt(px(4.0))
                            .text_size(px(12.0))
                            .text_color(rgb(UiConstants::TEXT_MUTED_RGB))
                            .child("Size:"),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                            .child(crate::ui::dialog_services::conflict_dialog::ConflictDialogState::format_size(size)),
                    )
                    .child(
                        div()
                            .mt(px(4.0))
                            .text_size(px(12.0))
                            .text_color(rgb(UiConstants::TEXT_MUTED_RGB))
                            .child("Modified:"),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                            .child(modified.to_string()),
                    )
                    .child(if let Some(created) = created {
                        div()
                            .child(
                                div()
                                    .mt(px(4.0))
                                    .text_size(px(12.0))
                                    .text_color(rgb(UiConstants::TEXT_MUTED_RGB))
                                    .child("Created:"),
                            )
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                                    .child(created.to_string()),
                            )
                    } else {
                        div()
                    }),
            )
    }

    /// Named Workspace Switcher modal (`Ctrl+Shift+W`).
    pub(super) fn build_workspace_switcher_dialog(
        input: &crate::ui::components::text_input::TextInputState,
        workspaces: &[crate::config::config::NamedWorkspace],
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        let v_close = view.clone();
        let v_save = view.clone();
        let save_name = input.text.clone();

        let mut list = div().flex().flex_col().gap(px(6.0)).w_full().max_h(px(260.0));
        if workspaces.is_empty() {
            list = list.child(
                div()
                    .py(px(16.0))
                    .text_size(px(12.5))
                    .text_color(rgb(UiConstants::TEXT_MUTED_RGB))
                    .child("No saved workspaces yet. Enter a name below to snapshot your tabs and panes."),
            );
        } else {
            for ws in workspaces {
                let name_load = ws.name.clone();
                let name_del = ws.name.clone();
                let v_load = view.clone();
                let v_del = view.clone();
                let tab_count = ws.tabs.len();
                list = list.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .px(px(10.0))
                        .py(px(8.0))
                        .rounded(px(6.0))
                        .bg(rgba(0xFFFFFF0Cu32))
                        .border(px(1.0))
                        .border_color(rgba(UiConstants::CARD_STROKE_RGBA))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight(600.0))
                                        .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                                        .child(ws.name.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(rgb(UiConstants::TEXT_MUTED_RGB))
                                        .child(format!("{tab_count} tab(s) · {}", ws.pane_layout)),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .px(px(10.0))
                                        .py(px(4.0))
                                        .rounded(px(4.0))
                                        .bg(rgb(crate::ui::constants::ThemePalette::current().accent_rgb))
                                        .text_size(px(12.0))
                                        .text_color(rgb(0x0B0B0Bu32))
                                        .font_weight(FontWeight(600.0))
                                        .cursor_pointer()
                                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                            let n = name_load.clone();
                                            v_load.update(cx, |this, cx| {
                                                this.restore_named_workspace(&n, cx);
                                                this.close_dialog(cx);
                                            });
                                        })
                                        .child("Load"),
                                )
                                .child(
                                    div()
                                        .px(px(8.0))
                                        .py(px(4.0))
                                        .rounded(px(4.0))
                                        .bg(rgba(0xFFFFFF14u32))
                                        .text_size(px(12.0))
                                        .text_color(rgb(UiConstants::TEXT_SECONDARY_RGB))
                                        .cursor_pointer()
                                        .hover(|s| s.bg(rgba(0xC42B1C55u32)))
                                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                            let n = name_del.clone();
                                            v_del.update(cx, |this, cx| {
                                                this.delete_named_workspace(&n, cx);
                                            });
                                        })
                                        .child("\u{E74D}"),
                                ),
                        ),
                );
            }
        }

        div()
            .flex()
            .flex_col()
            .w_full()
            .p(px(20.0))
            .gap(px(14.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(16.0))
                            .font_weight(FontWeight(600.0))
                            .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                            .child("Workspaces"),
                    )
                    .child(
                        div()
                            .cursor_pointer()
                            .text_size(px(12.0))
                            .text_color(rgb(UiConstants::TEXT_MUTED_RGB))
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                v_close.update(cx, |this, cx| this.close_dialog(cx));
                            })
                            .child("\u{E8BB}"),
                    ),
            )
            .child(list)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(8.0))
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(4.0))
                            .bg(rgba(0x00000033u32))
                            .border(px(1.0))
                            .border_color(rgba(UiConstants::CARD_STROKE_RGBA))
                            .text_size(px(12.5))
                            .text_color(if input.text.is_empty() {
                                rgb(UiConstants::TEXT_MUTED_RGB)
                            } else {
                                rgb(UiConstants::TEXT_PRIMARY_RGB)
                            })
                            .child(if input.text.is_empty() {
                                "New workspace name…".to_string()
                            } else {
                                input.text.clone()
                            }),
                    )
                    .child(
                        div()
                            .px(px(12.0))
                            .py(px(6.0))
                            .rounded(px(4.0))
                            .bg(rgb(crate::ui::constants::ThemePalette::current().accent_rgb))
                            .text_size(px(12.0))
                            .font_weight(FontWeight(600.0))
                            .text_color(rgb(0x0B0B0Bu32))
                            .cursor_pointer()
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                let n = save_name.trim().to_string();
                                if !n.is_empty() {
                                    v_save.update(cx, |this, cx| {
                                        this.save_named_workspace(n, cx);
                                        if let Some(
                                            crate::ui::components::dialogs::DialogType::WorkspaceSwitcher {
                                                ref mut input,
                                            },
                                        ) = this.state.active_dialog
                                        {
                                            input.set_text(String::new());
                                        }
                                        cx.notify();
                                    });
                                }
                            })
                            .child("Save Current"),
                    ),
            )
    }
}
