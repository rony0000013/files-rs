//! WizTree-style 2D Squarified Treemap & `dust`-style Disk Usage Analyzer Dialog.
//!
//! Uses `crate::core::disk_usage::layout_squarified` and `collect_directory_usage`
//! with zero main-thread blocking and full Fluent / Mica `ThemePalette` parity.

use crate::core::disk_usage::{layout_squarified, TreemapNode};
use crate::ui::constants::{ThemePalette, UiConstants};
use crate::ui::views::helpers::format_size;
use gpui::*;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq)]
pub struct DiskUsageDialogState {
    pub root_path: PathBuf,
    pub history: Vec<PathBuf>,
    pub nodes: Vec<TreemapNode>,
    pub total_bytes: u64,
    pub loading: bool,
    pub request_id: u64,
    pub hovered_index: Option<usize>,
    pub selected_index: Option<usize>,
    pub error: Option<String>,
    pub win_w: f32,
    pub win_h: f32,
}

impl PartialEq for TreemapNode {
    fn eq(&self, other: &Self) -> bool {
        self.path == other.path
            && self.size == other.size
            && self.is_dir == other.is_dir
            && self.name == other.name
    }
}

impl DiskUsageDialogState {
    pub fn new(root_path: PathBuf, request_id: u64) -> Self {
        Self {
            root_path,
            history: Vec::new(),
            nodes: Vec::new(),
            total_bytes: 0,
            loading: true,
            request_id,
            hovered_index: None,
            selected_index: None,
            error: None,
            win_w: 1120.0,
            win_h: 720.0,
        }
    }
}

const TREEMAP_PALETTE_DIR: [u32; 6] = [
    0x2B5B84FF, // steel blue
    0x3B6E8CFF, // slate cyan
    0x4F5D75FF, // indigo gray
    0x2A6F6AFF, // deep teal
    0x5A5278FF, // muted violet
    0x3E6B48FF, // moss green
];

const TREEMAP_PALETTE_FILE: [u32; 6] = [
    0x8C5E3CFF, // amber
    0x7A4960FF, // plum
    0x6E6435FF, // ochre
    0x4D6D7AFF, // mist blue
    0x7B5048FF, // terracotta
    0x5B6670FF, // gunmetal
];

fn color_for_node(node: &TreemapNode, idx: usize) -> u32 {
    if node.is_dir {
        TREEMAP_PALETTE_DIR[idx % TREEMAP_PALETTE_DIR.len()]
    } else {
        let ext_hash = node
            .path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.bytes().fold(idx, |acc, b| acc.wrapping_add(b as usize)))
            .unwrap_or(idx);
        TREEMAP_PALETTE_FILE[ext_hash % TREEMAP_PALETTE_FILE.len()]
    }
}

impl crate::ui::components::dialogs::DialogsView {
    pub fn build_disk_usage_dialog(
        state: &DiskUsageDialogState,
        view: Entity<crate::app::AppWindow>,
        win_w: f32,
        win_h: f32,
    ) -> impl IntoElement {
        let palette = ThemePalette::current();
        let modal_w = (win_w * 0.84).clamp(760.0, 1240.0);
        let modal_h = (win_h * 0.82).clamp(520.0, 820.0);
        let header_h = 52.0;
        let footer_h = 46.0;
        let body_h = (modal_h - header_h - footer_h - 24.0).max(260.0);
        let body_w = (modal_w - 32.0).max(520.0);
        let map_w = (body_w * 0.63).floor();
        let list_w = (body_w - map_w - 14.0).max(220.0);

        let rects = if !state.loading && !state.nodes.is_empty() {
            layout_squarified(state.nodes.clone(), map_w, body_h)
        } else {
            Vec::new()
        };

        let active_idx = state.hovered_index.or(state.selected_index);
        let active_node = active_idx.and_then(|i| state.nodes.get(i));

        // --- Header ---
        let v_back = view.clone();
        let v_up = view.clone();
        let v_refresh = view.clone();
        let v_close = view.clone();
        let root_for_refresh = state.root_path.clone();
        let can_back = !state.history.is_empty();
        let can_up = state.root_path.parent().is_some();

        let header = div()
            .w_full()
            .h(px(header_h))
            .px(px(16.0))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .border_b(px(1.0))
            .border_color(rgba(palette.card_stroke_rgba))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id("du-back")
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(5.0))
                            .bg(rgba(0xFFFFFF0Cu32))
                            .opacity(if can_back { 1.0 } else { 0.4 })
                            .cursor_pointer()
                            .text_size(px(12.0))
                            .font_family(UiConstants::FONT_ICONS)
                            .text_color(rgba(palette.text_primary_rgba))
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                cx.stop_propagation();
                                if can_back {
                                    v_back.update(cx, |this, cx| this.disk_usage_navigate_back(cx));
                                }
                            })
                            .child("\u{E72B}"),
                    )
                    .child(
                        div()
                            .id("du-up")
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(5.0))
                            .bg(rgba(0xFFFFFF0Cu32))
                            .opacity(if can_up { 1.0 } else { 0.4 })
                            .cursor_pointer()
                            .text_size(px(12.0))
                            .font_family(UiConstants::FONT_ICONS)
                            .text_color(rgba(palette.text_primary_rgba))
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                cx.stop_propagation();
                                if can_up {
                                    v_up.update(cx, |this, cx| this.disk_usage_drill_up(cx));
                                }
                            })
                            .child("\u{E74A}"),
                    )
                    .child(
                        div()
                            .id("du-refresh")
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(5.0))
                            .bg(rgba(0xFFFFFF0Cu32))
                            .cursor_pointer()
                            .text_size(px(12.0))
                            .font_family(UiConstants::FONT_ICONS)
                            .text_color(rgba(palette.text_primary_rgba))
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                cx.stop_propagation();
                                let p = root_for_refresh.clone();
                                v_refresh.update(cx, |this, cx| {
                                    this.open_disk_usage_analyzer(p, cx);
                                });
                            })
                            .child("\u{E72C}"),
                    )
                    .child(
                        div()
                            .text_size(px(14.0))
                            .font_weight(FontWeight(600.0))
                            .text_color(rgba(palette.text_primary_rgba))
                            .child("Disk Usage"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .text_size(px(12.0))
                            .text_color(rgba(palette.text_secondary_rgba))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(state.root_path.to_string_lossy().into_owned()),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .px(px(9.0))
                            .py(px(3.0))
                            .rounded(px(10.0))
                            .bg(rgba(0x60CDFF22u32))
                            .text_size(px(11.5))
                            .font_weight(FontWeight(600.0))
                            .text_color(rgb(0x60CDFF))
                            .child(if state.loading {
                                "Scanning…".to_string()
                            } else {
                                format!(
                                    "{} • {} items",
                                    format_size(state.total_bytes),
                                    state.nodes.len()
                                )
                            }),
                    )
                    .child(
                        div()
                            .id("du-close")
                            .w(px(28.0))
                            .h(px(28.0))
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(rgba(0xFFFFFF16u32)))
                            .text_size(px(12.0))
                            .font_family(UiConstants::FONT_ICONS)
                            .text_color(rgba(palette.text_secondary_rgba))
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                cx.stop_propagation();
                                v_close.update(cx, |this, cx| {
                                    this.state.active_dialog = None;
                                    cx.notify();
                                });
                            })
                            .child("\u{E711}"),
                    ),
            );

        // --- Left: 2D Squarified Treemap ---
        let mut map_canvas = div()
            .relative()
            .w(px(map_w))
            .h(px(body_h))
            .rounded(px(8.0))
            .bg(rgba(0x00000044u32))
            .border(px(1.0))
            .border_color(rgba(palette.card_stroke_rgba))
            .overflow_hidden();

        if state.loading {
            map_canvas = map_canvas.child(
                div()
                    .w_full()
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(13.0))
                    .text_color(rgba(palette.text_secondary_rgba))
                    .child("Calculating folder sizes…"),
            );
        } else if let Some(ref err) = state.error {
            map_canvas = map_canvas.child(
                div()
                    .w_full()
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(13.0))
                    .text_color(rgb(0xFF99A4))
                    .child(err.clone()),
            );
        } else if rects.is_empty() {
            map_canvas = map_canvas.child(
                div()
                    .w_full()
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(13.0))
                    .text_color(rgba(palette.text_muted_rgba))
                    .child("Folder is empty or contains zero-byte items."),
            );
        } else {
            for r in &rects {
                let idx = r.color_idx;
                let rw = (r.w - 1.5).max(1.0);
                let rh = (r.h - 1.5).max(1.0);
                let is_active = active_idx == Some(idx);
                let fill = color_for_node(&r.node, idx);
                let node_path = r.node.path.clone();
                let is_dir = r.node.is_dir;
                let v_click = view.clone();
                let show_label = rw >= 58.0 && rh >= 26.0;
                let show_size = rw >= 68.0 && rh >= 42.0;

                let mut tile = div()
                    .id(SharedString::from(format!("du-tile-{idx}")))
                    .absolute()
                    .left(px(r.x + 0.75))
                    .top(px(r.y + 0.75))
                    .w(px(rw))
                    .h(px(rh))
                    .rounded(px(3.0))
                    .bg(rgba(fill))
                    .border(px(if is_active { 1.5 } else { 0.5 }))
                    .border_color(if is_active {
                        rgb(0x60CDFF)
                    } else {
                        rgba(0x00000055u32)
                    })
                    .overflow_hidden()
                    .cursor_pointer()
                    .hover(|s| s.border_color(rgb(0xFFFFFF)))
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        cx.stop_propagation();
                        let p = node_path.clone();
                        v_click.update(cx, |this, cx| {
                            if is_dir {
                                this.open_disk_usage_analyzer(p, cx);
                            } else {
                                this.disk_usage_select_index(idx, cx);
                            }
                        });
                    });

                if show_label {
                    let mut inner = div()
                        .w_full()
                        .h_full()
                        .px(px(5.0))
                        .py(px(3.0))
                        .flex()
                        .flex_col()
                        .justify_start()
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_weight(FontWeight(600.0))
                                .text_color(rgb(0xFFFFFF))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(r.node.name.clone()),
                        );
                    if show_size {
                        inner = inner.child(
                            div()
                                .text_size(px(10.0))
                                .text_color(rgba(0xFFFFFFCCu32))
                                .child(format_size(r.node.size)),
                        );
                    }
                    tile = tile.child(inner);
                }

                map_canvas = map_canvas.child(tile);
            }
        }

        // --- Right: dust-style ranked list ---
        let mut ranked_list = div()
            .id("du-ranked-list")
            .w(px(list_w))
            .h(px(body_h))
            .rounded(px(8.0))
            .bg(rgba(palette.bg_card_rgba))
            .border(px(1.0))
            .border_color(rgba(palette.card_stroke_rgba))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .p(px(6.0))
            .gap(px(4.0));

        let max_size = state.nodes.first().map(|n| n.size).unwrap_or(1).max(1);
        for (idx, node) in state.nodes.iter().take(60).enumerate() {
            let pct_of_max = (node.size as f32 / max_size as f32).clamp(0.02, 1.0);
            let share_pct = node.share * 100.0;
            let bar_color = color_for_node(node, idx);
            let is_dir = node.is_dir;
            let p_click = node.path.clone();
            let p_trash = node.path.clone();
            let v_row = view.clone();
            let v_trash = view.clone();
            let is_selected = state.selected_index == Some(idx);

            ranked_list = ranked_list.child(
                div()
                    .id(SharedString::from(format!("du-row-{idx}")))
                    .w_full()
                    .px(px(8.0))
                    .py(px(6.0))
                    .rounded(px(5.0))
                    .bg(if is_selected {
                        rgba(0x60CDFF1Fu32)
                    } else {
                        rgba(0x00000000u32)
                    })
                    .hover(|s| s.bg(rgba(0xFFFFFF10u32)))
                    .cursor_pointer()
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        cx.stop_propagation();
                        let p = p_click.clone();
                        v_row.update(cx, |this, cx| {
                            if is_dir {
                                this.open_disk_usage_analyzer(p, cx);
                            } else {
                                this.disk_usage_select_index(idx, cx);
                            }
                        });
                    })
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .font_family(UiConstants::FONT_ICONS)
                                            .text_color(if is_dir {
                                                rgb(0xFCCB45)
                                            } else {
                                                rgb(0x60CDFF)
                                            })
                                            .child(if is_dir { "\u{E8B7}" } else { "\u{E8A5}" }),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(rgba(palette.text_primary_rgba))
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .child(node.name.clone()),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .text_size(px(10.5))
                                            .text_color(rgba(palette.text_muted_rgba))
                                            .child(format!("{:.1}%", share_pct)),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .font_weight(FontWeight(600.0))
                                            .text_color(rgba(palette.text_primary_rgba))
                                            .child(format_size(node.size)),
                                    )
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("du-trash-{idx}")))
                                            .px(px(4.0))
                                            .py(px(2.0))
                                            .rounded(px(4.0))
                                            .hover(|s| s.bg(rgba(0xE8112344u32)))
                                            .font_family(UiConstants::FONT_ICONS)
                                            .text_size(px(11.0))
                                            .text_color(rgba(palette.text_muted_rgba))
                                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                                cx.stop_propagation();
                                                let p = p_trash.clone();
                                                v_trash.update(cx, |this, cx| {
                                                    this.disk_usage_trash_item(p, cx);
                                                });
                                            })
                                            .child("\u{E74D}"),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(4.0))
                            .rounded(px(2.0))
                            .bg(rgba(0xFFFFFF12u32))
                            .overflow_hidden()
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(pct_of_max))
                                    .rounded(px(2.0))
                                    .bg(rgba(bar_color)),
                            ),
                    ),
            );
        }

        // --- Footer ---
        let mut footer_actions = div().flex().flex_row().items_center().gap(px(8.0));
        if let Some(node) = active_node {
            let p_open = node.path.clone();
            let p_trash = node.path.clone();
            let is_dir = node.is_dir;
            let v_open = view.clone();
            let v_trash = view.clone();
            footer_actions = footer_actions
                .child(
                    div()
                        .id("du-open-selected")
                        .px(px(10.0))
                        .py(px(4.0))
                        .rounded(px(5.0))
                        .bg(rgba(0xFFFFFF14u32))
                        .cursor_pointer()
                        .text_size(px(11.5))
                        .text_color(rgba(palette.text_primary_rgba))
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.stop_propagation();
                            let p = p_open.clone();
                            v_open.update(cx, |this, cx| {
                                this.state.active_dialog = None;
                                if is_dir {
                                    this.navigate(crate::core::path_util::FilesPath::new(p), cx);
                                } else {
                                    crate::storage::preview_service::open_file_cross_platform(&p);
                                }
                                cx.notify();
                            });
                        })
                        .child(if is_dir { "Open Folder" } else { "Open File" }),
                )
                .child(
                    div()
                        .id("du-trash-selected")
                        .px(px(10.0))
                        .py(px(4.0))
                        .rounded(px(5.0))
                        .bg(rgba(0xE8112333u32))
                        .cursor_pointer()
                        .text_size(px(11.5))
                        .text_color(rgb(0xFF99A4))
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.stop_propagation();
                            let p = p_trash.clone();
                            v_trash.update(cx, |this, cx| this.disk_usage_trash_item(p, cx));
                        })
                        .child("Move to Trash"),
                );
        }

        let footer = div()
            .w_full()
            .h(px(footer_h))
            .px(px(16.0))
            .border_t(px(1.0))
            .border_color(rgba(palette.card_stroke_rgba))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(rgba(palette.text_secondary_rgba))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(match active_node {
                        Some(n) => format!(
                            "{} • {} ({:.1}%)",
                            n.name,
                            format_size(n.size),
                            n.share * 100.0
                        ),
                        None => "Click any folder tile to drill down, or a file to inspect / trash."
                            .to_string(),
                    }),
            )
            .child(footer_actions);

        div()
            .w_full()
            .h_full()
            .bg(rgba(0x00000066u32))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                cx.stop_propagation();
                view.update(cx, |this, cx| {
                    this.state.active_dialog = None;
                    cx.notify();
                });
            })
            .child(
                div()
                    .w(px(modal_w))
                    .h(px(modal_h))
                    .rounded(px(12.0))
                    .bg(rgba(palette.bg_mica_root_rgba))
                    .border(px(1.0))
                    .border_color(rgba(palette.card_stroke_rgba))
                    .shadow_lg()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(header)
                    .child(
                        div()
                            .flex_1()
                            .w_full()
                            .px(px(16.0))
                            .py(px(12.0))
                            .flex()
                            .flex_row()
                            .gap(px(14.0))
                            .child(map_canvas)
                            .child(ranked_list),
                    )
                    .child(footer),
            )
    }
}
