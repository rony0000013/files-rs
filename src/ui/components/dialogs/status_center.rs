use super::*;

impl DialogsView {
    /// Status & Notification Center flyout (Files-community `StatusCenter.xaml` parity):
    /// Header + filter tabs (`All`, `Active`, `Completed`, `Alerts`) + "Clear completed",
    /// interactive cards with Pause/Resume, Cancel, Open Folder, 88px expandable SpeedGraph,
    /// pending conflict resolution cards, and notification history.
    pub(super) fn build_status_center(
        operations: &[crate::core::progress::FileOperationJob],
        expanded: &[uuid::Uuid],
        notifications: &[crate::ui::components::status_center::NotificationItem],
        conflicts: &[crate::ui::components::status_center::ConflictInfo],
        active_filter: crate::ui::components::status_center::StatusCenterFilter,
        selected_index: usize,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        use crate::core::progress::OperationStatus;
        use crate::ui::components::status_center::StatusCenterFilter;

        let v_head = view.clone();
        let active_count = operations
            .iter()
            .filter(|j| j.is_running_or_paused())
            .count();
        let completed_count = operations
            .iter()
            .filter(|j| matches!(j.status, OperationStatus::Completed))
            .count();
        let alert_count = operations
            .iter()
            .filter(|j| matches!(j.status, OperationStatus::Failed(_) | OperationStatus::Cancelled))
            .count()
            + notifications.len()
            + conflicts.len();

        let any_clearable = operations.iter().any(|j| !j.is_running_or_paused())
            || !notifications.is_empty();

        // 1. Header Bar (`HeaderGrid` in StatusCenter.xaml)
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .px(px(4.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(px(14.5))
                            .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                            .font_weight(FontWeight(600.0))
                            .child("Status Center"),
                    )
                    .children(if active_count > 0 {
                        Some(
                            div()
                                .px(px(7.0))
                                .py(px(2.0))
                                .rounded(px(10.0))
                                .bg(rgba(0x0078D438u32))
                                .text_size(px(10.5))
                                .font_weight(FontWeight(600.0))
                                .text_color(rgba(0x60CDFFFFu32))
                                .child(format!("{} active", active_count)),
                        )
                    } else {
                        None
                    }),
            )
            .child(if any_clearable {
                div()
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(5.0))
                    .bg(rgba(0xFFFFFF0Cu32))
                    .hover(|s| s.bg(rgba(UiConstants::BG_ITEM_HOVER_RGBA)))
                    .text_size(px(11.5))
                    .text_color(rgb(UiConstants::TEXT_SECONDARY_RGB))
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        v_head.update(cx, |this, cx| {
                            this.state.status_center.clear_finished();
                            this.sync_status_center_dialog();
                            cx.notify();
                        });
                    })
                    .child("Clear completed")
            } else {
                div()
            });

        // 2. Segmented Filter Tabs (`All` | `Active` | `Completed` | `Alerts`)
        let make_filter_pill = |label: &str, count: usize, filter: StatusCenterFilter| {
            let is_active = active_filter == filter;
            let v_f = view.clone();
            div()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(4.0))
                .flex_1()
                .py(px(4.0))
                .px(px(6.0))
                .rounded(px(5.0))
                .cursor_pointer()
                .bg(if is_active {
                    rgba(0x0078D438u32)
                } else {
                    rgba(0x00000000u32)
                })
                .border(px(1.0))
                .border_color(if is_active {
                    rgba(UiConstants::ACCENT_RGBA)
                } else {
                    rgba(0x00000000u32)
                })
                .hover(|s| {
                    s.bg(if is_active {
                        rgba(0x0078D448u32)
                    } else {
                        rgba(0xFFFFFF0Eu32)
                    })
                })
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    v_f.update(cx, |this, cx| {
                        this.state.status_center.active_filter = filter;
                        this.state.status_center.selected_index = 0;
                        this.sync_status_center_dialog();
                        cx.notify();
                    });
                })
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_weight(if is_active {
                            FontWeight(600.0)
                        } else {
                            FontWeight(400.0)
                        })
                        .text_color(if is_active {
                            rgba(UiConstants::TEXT_PRIMARY_RGBA)
                        } else {
                            rgba(UiConstants::TEXT_SECONDARY_RGBA)
                        })
                        .child(label.to_string()),
                )
                .children(if count > 0 {
                    Some(
                        div()
                            .px(px(4.5))
                            .rounded(px(6.0))
                            .bg(rgba(0xFFFFFF16u32))
                            .text_size(px(10.0))
                            .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                            .child(count.to_string()),
                    )
                } else {
                    None
                })
        };

        let total_all = operations.len() + notifications.len() + conflicts.len();
        let filter_bar = div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .p(px(3.0))
            .rounded(px(7.0))
            .bg(rgba(0x00000028u32))
            .border(px(1.0))
            .border_color(rgba(0xFFFFFF10u32))
            .child(make_filter_pill("All", total_all, StatusCenterFilter::All))
            .child(make_filter_pill(
                "Active",
                active_count,
                StatusCenterFilter::Active,
            ))
            .child(make_filter_pill(
                "Done",
                completed_count,
                StatusCenterFilter::Completed,
            ))
            .child(make_filter_pill(
                "Alerts",
                alert_count,
                StatusCenterFilter::Alerts,
            ));

        // 3. Collect filtered cards
        let mut cards: Vec<AnyElement> = Vec::new();
        let mut card_ordinal = 0usize;

        // 3a. Pending Conflict Cards (shown in All, Active, Alerts)
        if matches!(
            active_filter,
            StatusCenterFilter::All | StatusCenterFilter::Active | StatusCenterFilter::Alerts
        ) {
            for conflict in conflicts {
                let is_sel = card_ordinal == selected_index;
                card_ordinal += 1;
                cards.push(Self::conflict_card(conflict, is_sel, view.clone()).into_any_element());
            }
        }

        // 3b. File Operation Jobs (newest first, matching Files-community `StatusCenterItems.Insert(0, banner)`)
        for job in operations.iter().rev() {
            let include = match active_filter {
                StatusCenterFilter::All => true,
                StatusCenterFilter::Active => job.is_running_or_paused(),
                StatusCenterFilter::Completed => matches!(job.status, OperationStatus::Completed),
                StatusCenterFilter::Alerts => {
                    matches!(
                        job.status,
                        OperationStatus::Failed(_) | OperationStatus::Cancelled
                    )
                }
            };
            if !include {
                continue;
            }
            let is_exp = expanded.contains(&job.id);
            let is_sel = card_ordinal == selected_index;
            card_ordinal += 1;
            cards.push(Self::status_card(job, is_exp, is_sel, view.clone()).into_any_element());
        }

        // 3c. Notification History Cards (newest first)
        if matches!(
            active_filter,
            StatusCenterFilter::All | StatusCenterFilter::Alerts
        ) {
            for notif in notifications.iter().rev() {
                let is_exp = expanded.contains(&notif.id);
                let is_sel = card_ordinal == selected_index;
                card_ordinal += 1;
                cards.push(
                    Self::notification_card(notif, is_exp, is_sel, view.clone())
                        .into_any_element(),
                );
            }
        }

        let mut col = div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .w_full()
            .child(header)
            .child(filter_bar);

        if cards.is_empty() {
            col = col.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .items_center()
                    .justify_center()
                    .py(px(32.0))
                    .child(
                        div()
                            .w(px(44.0))
                            .h(px(44.0))
                            .rounded(px(22.0))
                            .bg(rgba(0xFFFFFF08u32))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                div()
                                    .text_size(px(22.0))
                                    .font_family(UiConstants::FONT_ICONS)
                                    .text_color(rgba(UiConstants::TEXT_MUTED_RGBA))
                                    .child("\u{E9D9}"),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(13.5))
                            .font_weight(FontWeight(600.0))
                            .text_color(rgb(UiConstants::TEXT_SECONDARY_RGB))
                            .child("No file operations"),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(rgba(UiConstants::TEXT_MUTED_RGBA))
                            .child("Ongoing transfers, speed graphs, and alerts appear here"),
                    ),
            );
        } else {
            col = col.child(
                div()
                    .id("status-center-scroll-list")
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .max_h(px(420.0))
                    .overflow_y_scroll()
                    .pr(px(2.0))
                    .children(cards),
            );
        }

        // Footer keyboard shortcuts bar
        col.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .pt(px(4.0))
                .border_t(px(1.0))
                .border_color(rgba(0xFFFFFF10u32))
                .text_size(px(10.5))
                .text_color(rgba(UiConstants::TEXT_MUTED_RGBA))
                .child("\u{2191}/\u{2193}: Select \u{2022} Space: Pause/Resume \u{2022} E: Graph \u{2022} Enter: Open \u{2022} Del: Dismiss"),
        )
    }

    pub(super) fn conflict_card(
        conflict: &crate::ui::components::status_center::ConflictInfo,
        is_selected: bool,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        let cid = conflict.id;
        let file_name = conflict
            .dest_path
            .as_path()
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| conflict.dest_path.to_string_lossy().to_string());
        let v_rep = view.clone();
        let v_keep = view.clone();
        let v_skip = view.clone();

        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .p(px(10.0))
            .rounded(px(8.0))
            .bg(rgba(0xF7B93E14u32))
            .border(px(1.0))
            .border_color(if is_selected {
                rgba(UiConstants::ACCENT_RGBA)
            } else {
                rgba(0xF7B93E66u32)
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .w(px(32.0))
                            .h(px(32.0))
                            .rounded(px(16.0))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(rgba(0xF7B93E30u32))
                            .child(
                                div()
                                    .text_size(px(15.0))
                                    .font_family(UiConstants::FONT_ICONS)
                                    .text_color(rgba(0xF7B93EFFu32))
                                    .child("\u{E7BA}"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight(600.0))
                                    .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                                    .child(format!("Conflict: {}", file_name)),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                                    .child("Destination file already exists"),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(6.0))
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(4.0))
                            .bg(rgba(0x0078D444u32))
                            .hover(|s| s.bg(rgba(0x0078D466u32)))
                            .cursor_pointer()
                            .text_size(px(11.0))
                            .font_weight(FontWeight(600.0))
                            .text_color(rgb(0xFFFFFF))
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                v_rep.update(cx, |this, cx| {
                                    this.state.status_center.remove_conflict(cid);
                                    this.sync_status_center_dialog();
                                    cx.notify();
                                });
                            })
                            .child("Replace"),
                    )
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(4.0))
                            .bg(rgba(0xFFFFFF14u32))
                            .hover(|s| s.bg(rgba(0xFFFFFF24u32)))
                            .cursor_pointer()
                            .text_size(px(11.0))
                            .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                v_keep.update(cx, |this, cx| {
                                    this.state.status_center.remove_conflict(cid);
                                    this.sync_status_center_dialog();
                                    cx.notify();
                                });
                            })
                            .child("Keep both"),
                    )
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(4.0))
                            .bg(rgba(0xFFFFFF0Cu32))
                            .hover(|s| s.bg(rgba(0xFFFFFF1Cu32)))
                            .cursor_pointer()
                            .text_size(px(11.0))
                            .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                v_skip.update(cx, |this, cx| {
                                    this.state.status_center.remove_conflict(cid);
                                    this.sync_status_center_dialog();
                                    cx.notify();
                                });
                            })
                            .child("Skip"),
                    ),
            )
    }

    pub(super) fn notification_card(
        notif: &crate::ui::components::status_center::NotificationItem,
        is_expanded: bool,
        is_selected: bool,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        use crate::ui::components::status_center::NotificationSeverity;
        let nid = notif.id;
        let dest = notif.target_path.clone();
        let is_alert = matches!(
            notif.severity,
            NotificationSeverity::Error | NotificationSeverity::Warning
        );
        let is_long = notif.message.len() > 72 || notif.message.contains('\n');
        let copy_text = format!("{}: {}", notif.title, notif.message);
        let v_dis = view.clone();
        let v_open = view.clone();
        let v_exp = view.clone();

        let (ring_bg, glyph, glyph_color) = match notif.severity {
            NotificationSeverity::Success => (rgba(0x107C1038u32), "\u{E73E}", rgba(0x6CCB5FFFu32)),
            NotificationSeverity::Error => (rgba(0xE8112338u32), "\u{E783}", rgba(0xF1707BFFu32)),
            NotificationSeverity::Warning => (rgba(0xF7B93E38u32), "\u{E7BA}", rgba(0xF7B93EFFu32)),
            NotificationSeverity::Info => (
                rgba(0x0078D438u32),
                "\u{E946}",
                rgba(UiConstants::ACCENT_RGBA),
            ),
        };

        let mut card = div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .p(px(10.0))
            .rounded(px(8.0))
            .bg(rgba(0xFFFFFF08u32))
            .border(px(1.0))
            .border_color(if is_selected {
                rgba(UiConstants::ACCENT_RGBA)
            } else {
                rgba(UiConstants::STROKE_RGBA)
            })
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(10.0))
                    .child(
                        div()
                            .w(px(32.0))
                            .h(px(32.0))
                            .rounded(px(16.0))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(ring_bg)
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .font_family(UiConstants::FONT_ICONS)
                                    .text_color(glyph_color)
                                    .child(glyph),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(0.0))
                            .gap(px(2.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .font_weight(FontWeight(600.0))
                                            .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .child(notif.title.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(10.5))
                                            .flex_shrink_0()
                                            .text_color(rgba(UiConstants::TEXT_MUTED_RGBA))
                                            .child(notif.elapsed_age_label()),
                                    ),
                            )
                            .child({
                                let msg_el = div()
                                    .text_size(px(11.5))
                                    .text_color(rgb(UiConstants::TEXT_SECONDARY_RGB));
                                if is_expanded || is_alert {
                                    msg_el.child(notif.message.clone())
                                } else {
                                    msg_el
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .child(notif.message.clone())
                                }
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .flex_shrink_0()
                            .children(if is_alert || is_long {
                                Some(
                                    div()
                                        .px(px(7.0))
                                        .py(px(4.0))
                                        .rounded(px(4.0))
                                        .bg(rgba(0xFFFFFF12u32))
                                        .hover(|s| s.bg(rgba(0xFFFFFF22u32)))
                                        .cursor_pointer()
                                        .text_size(px(10.5))
                                        .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                            cx.stop_propagation();
                                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                                copy_text.clone(),
                                            ));
                                        })
                                        .child("Copy"),
                                )
                            } else {
                                None
                            })
                            .children(if !is_alert && is_long {
                                Some(
                                    div()
                                        .w(px(26.0))
                                        .h(px(26.0))
                                        .rounded(px(4.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .hover(|s| s.bg(rgba(UiConstants::BG_ITEM_HOVER_RGBA)))
                                        .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                            v_exp.update(cx, |this, cx| {
                                                this.state.status_center.toggle_expanded(nid);
                                                this.sync_status_center_dialog();
                                                cx.notify();
                                            });
                                        })
                                        .child(
                                            div()
                                                .text_size(px(11.0))
                                                .font_family(UiConstants::FONT_ICONS)
                                                .child(if is_expanded {
                                                    "\u{E70E}"
                                                } else {
                                                    "\u{E70D}"
                                                }),
                                        ),
                                )
                            } else {
                                None
                            })
                            .children(dest.map(|target| {
                                div()
                                    .px(px(8.0))
                                    .py(px(4.0))
                                    .rounded(px(4.0))
                                    .bg(rgba(0x0078D433u32))
                                    .hover(|s| s.bg(rgba(0x0078D455u32)))
                                    .cursor_pointer()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight(600.0))
                                    .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        let p = target.clone();
                                        v_open.update(cx, |this, cx| {
                                            this.close_dialog(cx);
                                            let dir = if p.as_path().is_file() {
                                                p.parent().unwrap_or_else(|| p.clone())
                                            } else {
                                                p
                                            };
                                            this.navigate(dir, cx);
                                        });
                                    })
                                    .child("Open")
                            }))
                            .child(
                                div()
                                    .w(px(26.0))
                                    .h(px(26.0))
                                    .rounded(px(4.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgba(UiConstants::BG_ITEM_HOVER_RGBA)))
                                    .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        v_dis.update(cx, |this, cx| {
                                            this.state.status_center.remove_notification(nid);
                                            this.sync_status_center_dialog();
                                            cx.notify();
                                        });
                                    })
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .font_family(UiConstants::FONT_ICONS)
                                            .child("\u{E711}"),
                                    ),
                            ),
                    ),
            );
        if is_expanded && is_alert {
            card = card.child(
                div()
                    .p(px(8.0))
                    .rounded(px(5.0))
                    .bg(rgba(0x00000038u32))
                    .text_size(px(11.0))
                    .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                    .child(notif.message.clone()),
            );
        }
        card
    }

    pub(super) fn status_card(
        job: &crate::core::progress::FileOperationJob,
        expanded: bool,
        is_selected: bool,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        use crate::core::progress::{OpKind, OperationStatus};
        let running = job.is_running_or_paused();
        let paused = job.is_paused();
        let op_glyph = match job.kind {
            OpKind::Copy => "\u{E8C8}",
            OpKind::Move => "\u{E8C6}",
            OpKind::Delete => "\u{E74D}",
            OpKind::Extract => "\u{E8DE}",
            OpKind::Compress => "\u{E8B7}",
            OpKind::Git => "\u{E8AD}",
            OpKind::BulkRename => "\u{E8AC}",
            OpKind::Index => "\u{E721}",
            OpKind::Other => "\u{E9D9}",
        };
        let (ring, glyph, glyph_color) = match &job.status {
            OperationStatus::Pending => (
                rgba(0xFFFFFF20u32),
                op_glyph,
                rgba(UiConstants::TEXT_SECONDARY_RGBA),
            ),
            OperationStatus::InProgress { .. } => (
                rgba(0x0078D440u32),
                op_glyph,
                rgba(UiConstants::ACCENT_RGBA),
            ),
            OperationStatus::Paused { .. } => (
                rgba(0xF7B93E40u32),
                "\u{E769}",
                rgba(0xF7B93EFFu32),
            ),
            OperationStatus::Completed => (
                rgba(0x107C1040u32),
                "\u{E73E}",
                rgba(0x6CCB5FFFu32),
            ),
            OperationStatus::Failed(_) => (
                rgba(0xE8112340u32),
                "\u{E783}",
                rgba(0xF1707BFFu32),
            ),
            OperationStatus::Cancelled => (
                rgba(0xFFFFFF20u32),
                "\u{E711}",
                rgba(UiConstants::TEXT_SECONDARY_RGBA),
            ),
        };

        let subtitle = if running {
            Self::status_message(job)
        } else {
            match &job.status {
                OperationStatus::Completed => {
                    if let Some(ref dest) = job.destination_path {
                        format!("Completed \u{2022} {}", dest.to_string_lossy())
                    } else {
                        "Completed successfully".to_string()
                    }
                }
                OperationStatus::Failed(r) => format!("Failed: {}", r),
                OperationStatus::Cancelled => "Operation cancelled".to_string(),
                _ => String::new(),
            }
        };

        let mut card = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .p(px(10.0))
            .rounded(px(8.0))
            .bg(rgba(0xFFFFFF0Au32))
            .border(px(1.0))
            .border_color(if is_selected {
                rgba(UiConstants::ACCENT_RGBA)
            } else {
                rgba(UiConstants::STROKE_RGBA)
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .w(px(32.0))
                            .h(px(32.0))
                            .rounded(px(16.0))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(ring)
                            .child(
                                div()
                                    .text_size(px(15.0))
                                    .font_family(UiConstants::FONT_ICONS)
                                    .text_color(glyph_color)
                                    .child(glyph.to_string()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight(600.0))
                                    .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .child(job.name.clone()),
                            )
                            .child({
                                let is_failed = matches!(job.status, OperationStatus::Failed(_));
                                let sub_el = div()
                                    .text_size(px(11.5))
                                    .text_color(if paused {
                                        rgba(0xF7B93EFFu32)
                                    } else if is_failed {
                                        rgba(0xF1707BFFu32)
                                    } else {
                                        rgba(UiConstants::TEXT_SECONDARY_RGBA)
                                    });
                                if is_failed {
                                    sub_el.child(subtitle)
                                } else {
                                    sub_el
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .child(subtitle)
                                }
                            }),
                    )
                    .child(Self::status_actions(
                        job,
                        running,
                        paused,
                        expanded,
                        view.clone(),
                    )),
            );

        if running {
            card = card.child(Self::status_progress(job, expanded, view.clone()));
        }
        card
    }

    /// Right-side card buttons: Pause/Resume + Expand Chevron + Cancel (when running/paused),
    /// or Open Folder + Dismiss (when finished).
    pub(super) fn status_actions(
        job: &crate::core::progress::FileOperationJob,
        running: bool,
        paused: bool,
        expanded: bool,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        let id = job.id;
        let dest_path = job.destination_path.clone();
        let mut row = div().flex().items_center().gap(px(4.0)).flex_shrink_0();
        if running {
            // Pause / Resume button
            let v_pause = view.clone();
            row = row.child(
                div()
                    .w(px(28.0))
                    .h(px(28.0))
                    .rounded(px(4.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .bg(if paused {
                        rgba(0xF7B93E28u32)
                    } else {
                        rgba(0x00000000u32)
                    })
                    .hover(|s| s.bg(rgba(UiConstants::BG_ITEM_HOVER_RGBA)))
                    .text_color(if paused {
                        rgba(0xF7B93EFFu32)
                    } else {
                        rgba(UiConstants::TEXT_SECONDARY_RGBA)
                    })
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        v_pause.update(cx, |this, cx| {
                            this.toggle_pause_job(id, cx);
                        });
                    })
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_family(UiConstants::FONT_ICONS)
                            .child(if paused { "\u{E768}" } else { "\u{E769}" }),
                    ),
            );

            // Expand / Collapse SpeedGraph button
            let v_exp = view.clone();
            row = row.child(
                div()
                    .w(px(28.0))
                    .h(px(28.0))
                    .rounded(px(4.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(rgba(UiConstants::BG_ITEM_HOVER_RGBA)))
                    .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        v_exp.update(cx, |this, cx| {
                            this.state.status_center.toggle_expanded(id);
                            this.sync_status_center_dialog();
                            cx.notify();
                        });
                    })
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_family(UiConstants::FONT_ICONS)
                            .child(if expanded { "\u{E70E}" } else { "\u{E70D}" }),
                    ),
            );

            // Cancel button
            let v_cancel = view.clone();
            row = row.child(
                div()
                    .w(px(28.0))
                    .h(px(28.0))
                    .rounded(px(4.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(rgba(0xE8112344u32)))
                    .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        v_cancel.update(cx, |this, cx| {
                            this.state.progress_engine.request_cancel(id);
                            cx.notify();
                        });
                    })
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_family(UiConstants::FONT_ICONS)
                            .child("\u{E711}"),
                    ),
            );
        } else {
            if let crate::core::progress::OperationStatus::Failed(ref reason) = job.status {
                let err_copy = reason.clone();
                row = row.child(
                    div()
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(4.0))
                        .bg(rgba(0xFFFFFF12u32))
                        .hover(|s| s.bg(rgba(0xFFFFFF24u32)))
                        .cursor_pointer()
                        .text_size(px(11.0))
                        .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.stop_propagation();
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                err_copy.clone(),
                            ));
                        })
                        .child("Copy"),
                );
            }
            if let Some(dest) = dest_path {
                let v_open = view.clone();
                row = row.child(
                    div()
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(4.0))
                        .bg(rgba(0x0078D433u32))
                        .hover(|s| s.bg(rgba(0x0078D455u32)))
                        .cursor_pointer()
                        .text_size(px(11.0))
                        .font_weight(FontWeight(600.0))
                        .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            let p = dest.clone();
                            v_open.update(cx, |this, cx| {
                                this.close_dialog(cx);
                                let dir = if p.as_path().is_file() {
                                    p.parent().unwrap_or_else(|| p.clone())
                                } else {
                                    p
                                };
                                this.navigate(dir, cx);
                            });
                        })
                        .child("Open"),
                );
            }

            let v_dis = view.clone();
            row = row.child(
                div()
                    .w(px(28.0))
                    .h(px(28.0))
                    .rounded(px(4.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(rgba(UiConstants::BG_ITEM_HOVER_RGBA)))
                    .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        v_dis.update(cx, |this, cx| {
                            this.state.status_center.jobs.retain(|j| j.id != id);
                            this.state.status_center.expanded.retain(|e| *e != id);
                            this.sync_status_center_dialog();
                            cx.notify();
                        });
                    })
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_family(UiConstants::FONT_ICONS)
                            .child("\u{E711}"),
                    ),
            );
        }
        row
    }

    /// Progress bar + (when expanded) the 88px SpeedGraph and two-line item details (`StatusCenter.xaml`).
    pub(super) fn status_progress(
        job: &crate::core::progress::FileOperationJob,
        expanded: bool,
        _view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        let frac = job.progress_fraction();
        let paused = job.is_paused();
        let bar_color = if paused {
            rgba(0xF7B93EFFu32)
        } else {
            rgba(UiConstants::ACCENT_RGBA)
        };
        let mut col = div().flex().flex_col().gap(px(6.0));
        // Always render the determinate bar. A single active job is auto-expanded, so the
        // old `if !expanded` branch made the progress bar disappear exactly when users
        // watch an operation. Relative width keeps the fill correct at any card width.
        col = col.child(
            div()
                .relative()
                .h(px(4.5))
                .w_full()
                .rounded(px(2.5))
                .bg(rgba(0xFFFFFF24u32))
                .child(
                    div()
                        .absolute()
                        .left(px(0.0))
                        .top(px(0.0))
                        .h_full()
                        .w(relative(frac.clamp(0.01, 1.0)))
                        .rounded(px(2.5))
                        .bg(bar_color),
                ),
        );
        if expanded {
            col = col.child(Self::speed_graph(job));
            if !job.current_file.is_empty() {
                col = col.child(
                    div()
                        .text_size(px(11.5))
                        .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(format!("Name: {}", job.current_file)),
                );
            }
            col = col.child(
                div()
                    .text_size(px(11.0))
                    .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(Self::status_message(job)),
            );
        }
        col
    }

    /// Subtitle line: percentage • bytes • item count • speed • ETA.
    pub(super) fn status_message(job: &crate::core::progress::FileOperationJob) -> String {
        use crate::core::progress::{OpKind, OperationStatus};
        match &job.status {
            OperationStatus::InProgress {
                progress,
                bytes_processed,
                total_bytes,
                speed,
                eta,
            } => {
                let pct = (progress.clamp(0.0, 1.0) * 100.0).round() as u32;
                if job.kind == OpKind::Delete {
                    return format!(
                        "{}% \u{2022} {} of {} items",
                        pct,
                        bytes_processed.min(total_bytes),
                        total_bytes
                    );
                }
                if job.kind == OpKind::Index {
                    let mut parts = Vec::new();
                    if *total_bytes > 0 {
                        parts.push(format!("{}%", pct));
                        parts.push(format!(
                            "{} of {}",
                            Self::fmt_bytes(*bytes_processed),
                            Self::fmt_bytes(*total_bytes)
                        ));
                        if job.items_processed > 0 {
                            parts.push(format!("{} folders", job.items_processed));
                        }
                    } else {
                        parts.push(format!("{} folders scanned", job.items_processed));
                        parts.push(Self::fmt_bytes(*bytes_processed));
                    }
                    if *speed > 0.5 {
                        parts.push(format!("{}/s", Self::fmt_bytes(*speed as u64)));
                    }
                    if let Some(d) = eta {
                        let s = d.as_secs();
                        if s > 0 {
                            parts.push(if s >= 60 {
                                format!("{}m {}s left", s / 60, s % 60)
                            } else {
                                format!("{}s left", s)
                            });
                        }
                    }
                    return parts.join(" \u{2022} ");
                }
                let mut parts = Vec::new();
                parts.push(format!("{}%", pct));
                parts.push(format!(
                    "{} of {}",
                    Self::fmt_bytes(*bytes_processed),
                    Self::fmt_bytes(*total_bytes)
                ));
                if job.total_items > 1 {
                    parts.push(format!("{}/{} items", job.items_processed, job.total_items));
                }
                if *speed > 0.5 {
                    parts.push(format!("{}/s", Self::fmt_bytes(*speed as u64)));
                }
                if let Some(d) = eta {
                    let s = d.as_secs();
                    if s > 0 {
                        parts.push(if s >= 60 {
                            format!("{}m {}s left", s / 60, s % 60)
                        } else {
                            format!("{}s left", s)
                        });
                    }
                }
                parts.join(" \u{2022} ")
            }
            OperationStatus::Paused {
                progress,
                bytes_processed,
                total_bytes,
            } => {
                let pct = (progress.clamp(0.0, 1.0) * 100.0).round() as u32;
                format!(
                    "Paused ({}%) \u{2022} {} of {}",
                    pct,
                    Self::fmt_bytes(*bytes_processed),
                    Self::fmt_bytes(*total_bytes)
                )
            }
            _ => String::new(),
        }
    }

    /// 88px SpeedGraph (`MainGraphCartesianChartClipGrid` in `StatusCenter.xaml`):
    /// Cartesian gridlines + 28 trailing speed bars + top-right "Speed:" readout + progress fill bar.
    pub(super) fn speed_graph(job: &crate::core::progress::FileOperationJob) -> impl IntoElement {
        use crate::core::progress::OperationStatus;
        let speed = match &job.status {
            OperationStatus::InProgress { speed, .. } => *speed,
            _ => 0.0,
        };
        let paused = job.is_paused();
        let bar_color = if paused {
            rgba(0xF7B93ECCu32)
        } else {
            rgba(UiConstants::ACCENT_RGBA)
        };
        let samples: Vec<f32> = job
            .speed_history
            .iter()
            .rev()
            .take(28)
            .rev()
            .cloned()
            .collect();
        let max = samples.iter().cloned().fold(1.0f32, f32::max);
        let mut bars = div().flex().flex_row().items_end().gap(px(2.0)).h(px(68.0));
        for s in samples {
            let h = 4.0 + 62.0 * (s / max).clamp(0.0, 1.0);
            bars = bars.child(
                div()
                    .w(px(7.0))
                    .h(px(h))
                    .rounded_t(px(2.0))
                    .bg(bar_color),
            );
        }
        div()
            .relative()
            .flex()
            .items_end()
            .justify_between()
            .gap(px(8.0))
            .h(px(88.0))
            .px(px(10.0))
            .py(px(8.0))
            .rounded(px(6.0))
            .bg(rgba(0x00000030u32))
            .border(px(1.0))
            .border_color(rgba(UiConstants::STROKE_RGBA))
            .overflow_hidden()
            .child(div().flex_grow(1.0).flex().flex_row().items_end().child(bars))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_end()
                    .justify_between()
                    .h_full()
                    .flex_shrink_0()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_end()
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .text_color(rgb(UiConstants::TEXT_SECONDARY_RGB))
                                    .child("Speed:"),
                            )
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                                    .font_weight(FontWeight(600.0))
                                    .child(if paused {
                                        "Paused".to_string()
                                    } else if speed > 0.5 {
                                        format!("{}/s", Self::fmt_bytes(speed as u64))
                                    } else {
                                        "\u{2014}".to_string()
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .font_weight(FontWeight(600.0))
                            .text_color(rgba(0x60CDFFFFu32))
                            .child(format!(
                                "{:.0}%",
                                (job.progress_fraction() * 100.0).round()
                            )),
                    ),
            )
    }

    pub(super) fn fmt_bytes(n: u64) -> String {
        const U: [(&str, f64); 5] = [
            ("B", 1.0),
            ("KB", 1024.0),
            ("MB", 1024.0 * 1024.0),
            ("GB", 1024.0 * 1024.0 * 1024.0),
            ("TB", 1024.0 * 1024.0 * 1024.0 * 1024.0),
        ];
        let mut v = n as f64;
        let mut u = "B";
        for (name, size) in U.iter() {
            if v >= *size {
                u = name;
            }
        }
        let div = U.iter().find(|(name, _)| *name == u).map(|(_, s)| *s).unwrap_or(1.0);
        v /= div;
        if u == "B" {
            format!("{} {}", n, u)
        } else {
            format!("{:.1} {}", v, u)
        }
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::progress::{FileOperationJob, OpKind, OperationStatus};

    #[::core::prelude::rust_2024::test]
    fn test_index_status_message_formats_bytes_and_folders_cleanly() {
        let mut job = FileOperationJob {
            id: uuid::Uuid::new_v4(),
            name: "Indexing drive folder sizes".to_string(),
            kind: OpKind::Index,
            status: OperationStatus::InProgress {
                progress: 0.42,
                bytes_processed: 42 * 1024 * 1024,
                total_bytes: 100 * 1024 * 1024,
                speed: 10.0 * 1024.0 * 1024.0,
                eta: Some(std::time::Duration::from_secs(6)),
            },
            current_file: "C:\\Users".to_string(),
            destination_path: None,
            items_processed: 1234,
            total_items: 0,
            speed_history: Vec::new(),
            created_at: std::time::Instant::now(),
        };
        let msg = DialogsView::status_message(&job);
        assert!(msg.contains("42%"), "got: {msg}");
        assert!(msg.contains("42.0 MB of 100.0 MB"), "got: {msg}");
        assert!(msg.contains("1234 folders"), "got: {msg}");
        assert!(msg.contains("10.0 MB/s"), "got: {msg}");
        assert!(msg.contains("6s left"), "got: {msg}");
        assert!(msg.contains('\u{2022}'), "expected bullet separator in: {msg}");
        assert!(!msg.contains("â€"), "unexpected mojibake in: {msg}");

        job.status = OperationStatus::InProgress {
            progress: 0.0,
            bytes_processed: 5 * 1024 * 1024,
            total_bytes: 0,
            speed: 0.0,
            eta: None,
        };
        let msg_unknown_total = DialogsView::status_message(&job);
        assert!(msg_unknown_total.contains("1234 folders scanned"), "got: {msg_unknown_total}");
        assert!(msg_unknown_total.contains("5.0 MB"), "got: {msg_unknown_total}");
        assert!(!msg_unknown_total.contains(" of "), "should not print fake total: {msg_unknown_total}");
    }
}
