use super::*;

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
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        let v_cancel = view.clone();
        let count = indices.len();

        div()
            .flex_col()
            .gap(px(16.0))
            .child(
                div()
                    .text_size(AbsoluteLength::Pixels(px(18.0)))
                    .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                    .font_weight(FontWeight(600.0))
                    .child(format!("Bulk Rename ({} items)", count)),
            )
            .child(
                div()
                    .flex_col()
                    .gap(px(8.0))
                    .child(Self::build_rename_field("Find", "text to find"))
                    .child(Self::build_rename_field("Replace", "replacement text")),
            )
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
                    .child(Self::build_button("Rename All", true, {
                        let v = v_cancel.clone();
                        move |_, _, cx| {
                            v.update(cx, |this, cx| this.close_dialog(cx));
                        }
                    })),
            )
    }

    pub(super) fn build_rename_field(label: &str, placeholder: &str) -> impl IntoElement {
        div()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .text_size(AbsoluteLength::Pixels(px(12.0)))
                    .text_color(rgb(UiConstants::TEXT_SECONDARY_RGB))
                    .child(label.to_string()),
            )
            .child(
                div()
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
                            .text_color(rgb(UiConstants::TEXT_MUTED_RGB))
                            .child(placeholder.to_string()),
                    ),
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

    pub(super) fn build_command_palette_dialog(view: Entity<crate::app::AppWindow>) -> impl IntoElement {
        let _v_close = view.clone();

        div()
            .flex_col()
            .gap(px(8.0))
            .child(
                // Search box
                div()
                    .flex()
                    .items_center()
                    .h(px(40.0))
                    .bg(rgba(0xFFFFFF10u32))
                    .border(px(1.0))
                    .border_color(rgba(UiConstants::STROKE_RGBA))
                    .rounded(px(6.0))
                    .px(px(12.0))
                    .child(
                        div()
                            .text_color(rgb(UiConstants::TEXT_MUTED_RGB))
                            .child("Search commands..."),
                    ),
            )
            .child(
                // Command list
                div()
                    .flex_col()
                    .max_h(px(300.0))
                    // .overflow_y_scroll()
                    .child(Self::build_command_item("Navigate: Home", "Alt+Home"))
                    .child(Self::build_command_item("View: Details", "Ctrl+1"))
                    .child(Self::build_command_item("View: Grid", "Ctrl+2"))
                    .child(Self::build_command_item("File: New Folder", "Ctrl+Shift+N"))
                    .child(Self::build_command_item("File: New File", "Ctrl+N"))
                    .child(Self::build_command_item(
                        "Window: New Window",
                        "Ctrl+Shift+W",
                    )),
            )
    }

    pub(super) fn build_command_item(label: &str, shortcut: &str) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .justify_between()
            .px(px(8.0))
            .py(px(8.0))
            .rounded(px(4.0))
            .hover(|s| s.bg(rgba(0xFFFFFF15u32)))
            .cursor_pointer()
            .child(
                div()
                    .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                    .child(label.to_string()),
            )
            .child(
                div()
                    .text_color(rgb(UiConstants::TEXT_MUTED_RGB))
                    .text_size(AbsoluteLength::Pixels(px(12.0)))
                    .child(shortcut.to_string()),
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
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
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
                    .child("File Conflict"),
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
                    .child(Self::build_button("Replace", true, move |_, _, cx| {
                        v_replace.update(cx, |this, cx| {
                            if let Some(crate::ui::components::dialogs::DialogType::Conflict {
                                ref mut state,
                            }) = this.state.active_dialog
                            {
                                state.choose(ConflictResolution::Replace);
                                cx.notify();
                            }
                        });
                    }))
                    .child(Self::build_button("Skip", false, move |_, _, cx| {
                        v_skip.update(cx, |this, cx| {
                            if let Some(crate::ui::components::dialogs::DialogType::Conflict {
                                ref mut state,
                            }) = this.state.active_dialog
                            {
                                state.choose(ConflictResolution::Skip);
                                cx.notify();
                            }
                        });
                    }))
                    .child(Self::build_button("Rename", false, move |_, _, cx| {
                        v_rename.update(cx, |this, cx| {
                            if let Some(crate::ui::components::dialogs::DialogType::Conflict {
                                ref mut state,
                            }) = this.state.active_dialog
                            {
                                state.choose(ConflictResolution::Rename);
                                cx.notify();
                            }
                        });
                    })),
            )
            // "Apply to all" checkbox
            .child(Self::properties_checkbox(
                "Apply to all conflicts",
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
                    .child(Self::build_button("Cancel", false, move |_, _, cx| {
                        v_cancel.update(cx, |this, cx| this.close_dialog(cx));
                    })),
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
}
