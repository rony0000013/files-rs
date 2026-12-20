//! WizTree-style 2D Squarified Treemap & `dust`-style Disk Usage Analyzer Dialog.
//!
//! Self-framed Fluent dark glass modal with clickable breadcrumbs,
//! `Split | Treemap | List` segmented view toggle, and zero-block background scanning.

use crate::core::disk_usage::{layout_squarified, TreemapNode};
use crate::ui::constants::UiConstants;
use crate::ui::views::helpers::format_size;
use gpui::*;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiskUsageViewMode {
    #[default]
    Split,
    Treemap,
    List,
}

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
    pub view_mode: DiskUsageViewMode,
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
            view_mode: DiskUsageViewMode::Split,
        }
    }
}

const TREEMAP_PALETTE_DIR: [u32; 6] = [
    0x1E4E79FF, // Fluent deep cerulean
    0x1F5E6EFF, // deep teal
    0x334770FF, // steel indigo
    0x275B4CFF, // forest jade
    0x4C3F6EFF, // muted iris
    0x5E4A2BFF, // warm bronze
];

const TREEMAP_PALETTE_FILE: [u32; 6] = [
    0x7A492EFF, // copper
    0x6A3B54FF, // plum
    0x5A552EFF, // olive gold
    0x395663FF, // slate sky
    0x6B403BFF, // terracotta
    0x485159FF, // cool graphite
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
        let modal_w = (win_w * 0.86).clamp(800.0, 1440.0);
        let modal_h = (win_h * 0.84).clamp(540.0, 920.0);
        let header_h = 54.0;
        let footer_h = 46.0;
        let pad_x = 18.0;
        let gap = 14.0;
        let body_h = (modal_h - header_h - footer_h - 28.0).max(280.0);
        let body_w = (modal_w - pad_x * 2.0).max(600.0);

        let (map_w, list_w) = match state.view_mode {
            DiskUsageViewMode::Split => {
                let mw = (body_w * 0.64).floor();
                let lw = (body_w - mw - gap).max(240.0);
                (mw, lw)
            }
            DiskUsageViewMode::Treemap => (body_w, 0.0),
            DiskUsageViewMode::List => (0.0, body_w),
        };

        let rects = if !state.loading && !state.nodes.is_empty() && map_w > 10.0 {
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

        // Build clickable breadcrumb chips (last 3 components)
        let mut crumbs: Vec<(String, PathBuf)> = Vec::new();
        let mut cur = Some(state.root_path.as_path());
        while let Some(p) = cur {
            let label = p
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| p.to_string_lossy().into_owned());
            crumbs.push((label, p.to_path_buf()));
            cur = p.parent();
            if crumbs.len() >= 3 {
                break;
            }
        }
        crumbs.reverse();

        let mut crumb_row = div()
            .flex_1()
            .min_w(px(0.0))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.0))
            .overflow_hidden();
        for (i, (label, path)) in crumbs.into_iter().enumerate() {
            if i > 0 {
                crumb_row = crumb_row.child(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgba(0xFFFFFF44u32))
                        .child("›"),
                );
            }
            let v_c = view.clone();
            let p_c = path.clone();
            crumb_row = crumb_row.child(
                div()
                    .id(SharedString::from(format!("du-crumb-{i}")))
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(6.0))
                    .bg(rgba(0xFFFFFF0Au32))
                    .hover(|s| s.bg(rgba(0xFFFFFF18u32)))
                    .cursor_pointer()
                    .text_size(px(12.0))
                    .font_weight(FontWeight(500.0))
                    .text_color(rgb(0xF0F0F3))
                    .whitespace_nowrap()
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        cx.stop_propagation();
                        let p = p_c.clone();
                        v_c.update(cx, |this, cx| this.open_disk_usage_analyzer(p, cx));
                    })
                    .child(label),
            );
        }

        // Segmented view toggle (Split | Treemap | List)
        let mut seg = div()
            .p(px(2.0))
            .rounded(px(7.0))
            .bg(rgba(0xFFFFFF0Cu32))
            .border(px(1.0))
            .border_color(rgba(0xFFFFFF14u32))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(2.0));
        for (mode, label) in [
            (DiskUsageViewMode::Split, "Split"),
            (DiskUsageViewMode::Treemap, "Treemap"),
            (DiskUsageViewMode::List, "List"),
        ] {
            let sel = state.view_mode == mode;
            let v_m = view.clone();
            seg = seg.child(
                div()
                    .id(SharedString::from(format!("du-mode-{label}")))
                    .px(px(10.0))
                    .py(px(3.0))
                    .rounded(px(5.0))
                    .bg(if sel {
                        rgba(UiConstants::ACCENT_RGBA)
                    } else {
                        rgba(0x00000000u32)
                    })
                    .cursor_pointer()
                    .text_size(px(11.0))
                    .font_weight(if sel {
                        FontWeight(600.0)
                    } else {
                        FontWeight(400.0)
                    })
                    .text_color(if sel {
                        rgb(0xFFFFFF)
                    } else {
                        rgba(0xFFFFFFB0u32)
                    })
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        cx.stop_propagation();
                        v_m.update(cx, |this, cx| this.disk_usage_set_view_mode(mode, cx));
                    })
                    .child(label),
            );
        }

        let header = div()
            .w_full()
            .h(px(header_h))
            .px(px(pad_x))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .border_b(px(1.0))
            .border_color(rgba(0xFFFFFF14u32))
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
                            .id("du-back")
                            .w(px(28.0))
                            .h(px(28.0))
                            .rounded(px(6.0))
                            .bg(rgba(0xFFFFFF0Au32))
                            .hover(|s| s.bg(rgba(0xFFFFFF18u32)))
                            .opacity(if can_back { 1.0 } else { 0.35 })
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(11.0))
                            .font_family(UiConstants::FONT_ICONS)
                            .text_color(rgb(0xF0F0F3))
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
                            .w(px(28.0))
                            .h(px(28.0))
                            .rounded(px(6.0))
                            .bg(rgba(0xFFFFFF0Au32))
                            .hover(|s| s.bg(rgba(0xFFFFFF18u32)))
                            .opacity(if can_up { 1.0 } else { 0.35 })
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(11.0))
                            .font_family(UiConstants::FONT_ICONS)
                            .text_color(rgb(0xF0F0F3))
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
                            .w(px(28.0))
                            .h(px(28.0))
                            .rounded(px(6.0))
                            .bg(rgba(0xFFFFFF0Au32))
                            .hover(|s| s.bg(rgba(0xFFFFFF18u32)))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(11.0))
                            .font_family(UiConstants::FONT_ICONS)
                            .text_color(rgb(0xF0F0F3))
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                cx.stop_propagation();
                                let p = root_for_refresh.clone();
                                v_refresh.update(cx, |this, cx| {
                                    this.open_disk_usage_analyzer(p, cx);
                                });
                            })
                            .child("\u{E72C}"),
                    )
                    .child(crumb_row),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .child(seg)
                    .child(
                        div()
                            .px(px(10.0))
                            .py(px(4.0))
                            .rounded(px(10.0))
                            .bg(rgba(0x60CDFF1Fu32))
                            .text_size(px(11.5))
                            .font_weight(FontWeight(600.0))
                            .text_color(rgb(0x60CDFF))
                            .child(if state.loading {
                                "Scanning…".to_string()
                            } else {
                                format!(
                                    "{} · {} items",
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
                            .hover(|s| s.bg(rgba(0xE8112355u32)))
                            .text_size(px(11.0))
                            .font_family(UiConstants::FONT_ICONS)
                            .text_color(rgb(0xF0F0F3))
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

        // --- Body ---
        let mut body_row = div()
            .flex_1()
            .w_full()
            .px(px(pad_x))
            .py(px(14.0))
            .flex()
            .flex_row()
            .gap(px(gap));

        if map_w > 10.0 {
            let mut map_canvas = div()
                .flex_shrink_0()
                .relative()
                .w(px(map_w))
                .h(px(body_h))
                .rounded(px(10.0))
                .bg(rgba(0x0A0B0E99u32))
                .border(px(1.0))
                .border_color(rgba(0xFFFFFF12u32))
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
                        .text_color(rgba(0xFFFFFF99u32))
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
                        .text_color(rgba(0xFFFFFF66u32))
                        .child("No non-empty items found in this folder."),
                );
            } else {
                for r in &rects {
                    let idx = r.color_idx;
                    let rw = (r.w - 3.0).max(1.0);
                    let rh = (r.h - 3.0).max(1.0);
                    let is_active = active_idx == Some(idx);
                    let fill = color_for_node(&r.node, idx);
                    let node_path = r.node.path.clone();
                    let is_dir = r.node.is_dir;
                    let v_click = view.clone();
                    let show_label = rw >= 60.0 && rh >= 28.0;
                    let show_size = rw >= 72.0 && rh >= 46.0;

                    let mut tile = div()
                        .id(SharedString::from(format!("du-tile-{idx}")))
                        .absolute()
                        .left(px(r.x + 1.5))
                        .top(px(r.y + 1.5))
                        .w(px(rw))
                        .h(px(rh))
                        .rounded(px(6.0))
                        .bg(rgba(fill))
                        .border(px(if is_active { 1.5 } else { 1.0 }))
                        .border_color(if is_active {
                            rgb(0x60CDFF)
                        } else {
                            rgba(0xFFFFFF22u32)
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
                            .px(px(8.0))
                            .py(px(6.0))
                            .flex()
                            .flex_col()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(5.0))
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .font_family(UiConstants::FONT_ICONS)
                                            .text_color(rgba(0xFFFFFFCCu32))
                                            .child(if is_dir { "\u{E8B7}" } else { "\u{E8A5}" }),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .text_size(px(11.5))
                                            .font_weight(FontWeight(600.0))
                                            .text_color(rgb(0xFFFFFF))
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .child(r.node.name.clone()),
                                    ),
                            );
                        if show_size {
                            inner = inner.child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(rgba(0xFFFFFFCCu32))
                                    .child(format!(
                                        "{} · {:.1}%",
                                        format_size(r.node.size),
                                        r.node.share * 100.0
                                    )),
                            );
                        }
                        tile = tile.child(inner);
                    }

                    map_canvas = map_canvas.child(tile);
                }
            }
            body_row = body_row.child(map_canvas);
        }

        if list_w > 10.0 {
            let mut ranked_list = div()
                .id("du-ranked-list")
                .flex_shrink_0()
                .w(px(list_w))
                .h(px(body_h))
                .rounded(px(10.0))
                .bg(rgba(0xFFFFFF07u32))
                .border(px(1.0))
                .border_color(rgba(0xFFFFFF12u32))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .p(px(8.0))
                .gap(px(5.0));

            let max_size = state.nodes.first().map(|n| n.size).unwrap_or(1).max(1);
            for (idx, node) in state.nodes.iter().take(80).enumerate() {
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
                        .px(px(10.0))
                        .py(px(7.0))
                        .rounded(px(7.0))
                        .bg(if is_selected {
                            rgba(0x60CDFF22u32)
                        } else {
                            rgba(0xFFFFFF05u32)
                        })
                        .hover(|s| s.bg(rgba(0xFFFFFF12u32)))
                        .cursor_pointer()
                        .flex()
                        .flex_col()
                        .gap(px(5.0))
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
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(7.0))
                                        .child(
                                            div()
                                                .text_size(px(12.5))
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
                                                .text_size(px(12.0))
                                                .text_color(rgb(0xF0F0F3))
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
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .text_size(px(10.5))
                                                .text_color(rgba(0xFFFFFF80u32))
                                                .child(format!("{:.1}%", share_pct)),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .font_weight(FontWeight(600.0))
                                                .text_color(rgb(0xF0F0F3))
                                                .child(format_size(node.size)),
                                        )
                                        .child(
                                            div()
                                                .id(SharedString::from(format!("du-trash-{idx}")))
                                                .w(px(22.0))
                                                .h(px(22.0))
                                                .rounded(px(5.0))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .hover(|s| s.bg(rgba(0xE8112355u32)))
                                                .font_family(UiConstants::FONT_ICONS)
                                                .text_size(px(11.0))
                                                .text_color(rgba(0xFFFFFF80u32))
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
                                .h(px(3.5))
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
            body_row = body_row.child(ranked_list);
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
                        .px(px(12.0))
                        .py(px(5.0))
                        .rounded(px(6.0))
                        .bg(rgba(0xFFFFFF14u32))
                        .hover(|s| s.bg(rgba(0xFFFFFF22u32)))
                        .cursor_pointer()
                        .text_size(px(11.5))
                        .text_color(rgb(0xF0F0F3))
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
                        .px(px(12.0))
                        .py(px(5.0))
                        .rounded(px(6.0))
                        .bg(rgba(0xE8112333u32))
                        .hover(|s| s.bg(rgba(0xE8112355u32)))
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
            .px(px(pad_x))
            .border_t(px(1.0))
            .border_color(rgba(0xFFFFFF12u32))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(rgba(0xFFFFFF99u32))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(match active_node {
                        Some(n) => format!(
                            "{} · {} ({:.1}%)",
                            n.name,
                            format_size(n.size),
                            n.share * 100.0
                        ),
                        None => "Click any folder tile to drill down, or select a file to open / move to Trash."
                            .to_string(),
                    }),
            )
            .child(footer_actions);

        div()
            .w_full()
            .h_full()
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
                    .rounded(px(14.0))
                    .bg(rgba(0x16161AF5u32))
                    .border(px(1.0))
                    .border_color(rgba(0xFFFFFF18u32))
                    .shadow_lg()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(header)
                    .child(body_row)
                    .child(footer),
            )
    }
}
