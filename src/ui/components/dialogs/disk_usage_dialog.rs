//! WizTree-style 2D Squarified Treemap & Disk Usage Analyzer (Full Tab View).
//!
//! Features:
//! - Deterministic per-extension coloring (top 24 extensions get guaranteed unique hues)
//! - Optional `Free Space` block toggle on drive roots
//! - Fine-grained nested fragments down to tiny sub-tiles with adaptive borders
//! - Live parallel scan progress bar, file/folder counters, speed, and ETA
//! - Accurate folder hover details (header strip hover + sub-tile leave restores parent folder)
//! - Truncated breadcrumbs & inspector text so top/bottom action buttons never overflow
//! - Ctrl+Click multi-selection + right-click context menu (single & combined multi-select)

use crate::core::disk_usage::{
    layout_squarified, DiskUsageScanProgress, DiskUsageScanResult, ExtensionStat, TreemapNode,
};
use crate::ui::constants::UiConstants;
use crate::ui::views::helpers::{format_size, format_system_time};
use gpui::*;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiskUsageViewMode {
    #[default]
    Split,
    Treemap,
    List,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiskUsageListTab {
    #[default]
    Folders,
    TopFiles,
    FileTypes,
}

#[derive(Debug, Clone)]
pub struct DiskUsageDialogState {
    pub root_path: PathBuf,
    pub history: Vec<PathBuf>,
    pub nodes: Vec<TreemapNode>,
    pub extension_stats: Vec<ExtensionStat>,
    pub extension_colors: HashMap<String, u32>,
    pub largest_files: Vec<TreemapNode>,
    pub total_bytes: u64,
    pub total_files: u64,
    pub total_folders: u64,
    pub scan_ms: u64,
    pub drive_total_bytes: Option<u64>,
    pub drive_free_bytes: Option<u64>,
    pub show_free_space: bool,
    pub loading: bool,
    pub progress: Option<Arc<DiskUsageScanProgress>>,
    pub request_id: u64,
    pub hovered_index: Option<usize>,
    pub hovered_node: Option<TreemapNode>,
    pub selected_index: Option<usize>,
    pub selected_node: Option<TreemapNode>,
    pub selected_paths: HashSet<PathBuf>,
    pub filter_extension: Option<String>,
    pub error: Option<String>,
    pub win_w: f32,
    pub win_h: f32,
    pub view_mode: DiskUsageViewMode,
    pub list_tab: DiskUsageListTab,
}

impl PartialEq for TreemapNode {
    fn eq(&self, other: &Self) -> bool {
        self.path == other.path
            && self.size == other.size
            && self.is_dir == other.is_dir
            && self.is_free_space == other.is_free_space
            && self.name == other.name
    }
}

impl PartialEq for DiskUsageDialogState {
    fn eq(&self, other: &Self) -> bool {
        self.root_path == other.root_path
            && self.request_id == other.request_id
            && self.loading == other.loading
            && self.total_bytes == other.total_bytes
            && self.show_free_space == other.show_free_space
            && self.view_mode == other.view_mode
            && self.list_tab == other.list_tab
            && self.hovered_index == other.hovered_index
            && self.selected_index == other.selected_index
            && self.selected_paths == other.selected_paths
            && self.filter_extension == other.filter_extension
    }
}

impl DiskUsageDialogState {
    pub fn new(root_path: PathBuf, request_id: u64) -> Self {
        Self {
            root_path,
            history: Vec::new(),
            nodes: Vec::new(),
            extension_stats: Vec::new(),
            extension_colors: HashMap::new(),
            largest_files: Vec::new(),
            total_bytes: 0,
            total_files: 0,
            total_folders: 0,
            scan_ms: 0,
            drive_total_bytes: None,
            drive_free_bytes: None,
            show_free_space: false,
            loading: true,
            progress: None,
            request_id,
            hovered_index: None,
            hovered_node: None,
            selected_index: None,
            selected_node: None,
            selected_paths: HashSet::new(),
            filter_extension: None,
            error: None,
            win_w: 1120.0,
            win_h: 720.0,
            view_mode: DiskUsageViewMode::Split,
            list_tab: DiskUsageListTab::Folders,
        }
    }

    pub fn apply_scan_result(&mut self, res: DiskUsageScanResult) {
        self.nodes = res.nodes;
        self.extension_stats = res.extension_stats;
        self.extension_colors = res.extension_colors;
        self.largest_files = res.largest_files;
        self.total_bytes = res.total_bytes;
        self.total_files = res.total_files;
        self.total_folders = res.total_folders;
        self.scan_ms = res.scan_ms;
        self.drive_total_bytes = res.drive_total_bytes;
        self.drive_free_bytes = res.drive_free_bytes;
        self.loading = false;
        self.progress = None;
        self.hovered_index = None;
        self.hovered_node = None;
        self.selected_index = None;
        self.selected_node = None;
        self.selected_paths.clear();
    }

    pub fn active_node(&self) -> Option<&TreemapNode> {
        self.hovered_node
            .as_ref()
            .or_else(|| self.hovered_index.and_then(|i| self.nodes.get(i)))
            .or(self.selected_node.as_ref())
            .or_else(|| self.selected_index.and_then(|i| self.nodes.get(i)))
    }

    /// Nodes to render in the treemap, optionally appending the drive `Free Space` block.
    fn display_nodes(&self) -> (Vec<TreemapNode>, u64) {
        if self.show_free_space
            && let Some(free) = self.drive_free_bytes
            && free > 0
        {
            let total_with_free = self.total_bytes.saturating_add(free);
            let denom = total_with_free.max(1) as f32;
            let mut list: Vec<TreemapNode> = self
                .nodes
                .iter()
                .map(|n| {
                    let mut c = n.clone();
                    c.share = c.size as f32 / denom;
                    c
                })
                .collect();
            list.push(TreemapNode::free_space(&self.root_path, free, total_with_free));
            return (list, total_with_free);
        }
        (self.nodes.clone(), self.total_bytes)
    }

    fn selected_total_bytes(&self) -> u64 {
        let mut sum = 0u64;
        let mut seen = HashSet::new();
        for n in &self.nodes {
            if self.selected_paths.contains(&n.path) && seen.insert(&n.path) {
                sum = sum.saturating_add(n.size);
            }
            for ch in &n.children {
                if self.selected_paths.contains(&ch.path) && seen.insert(&ch.path) {
                    sum = sum.saturating_add(ch.size);
                }
            }
        }
        for f in &self.largest_files {
            if self.selected_paths.contains(&f.path) && seen.insert(&f.path) {
                sum = sum.saturating_add(f.size);
            }
        }
        sum
    }
}

fn node_matches_ext_filter(node: &TreemapNode, filter_ext: Option<&str>) -> bool {
    let Some(target) = filter_ext else {
        return true;
    };
    if node.is_free_space {
        return false;
    }
    if !node.is_dir {
        return node.extension == target;
    }
    if node.extension == target {
        return true;
    }
    node.children
        .iter()
        .any(|c| node_matches_ext_filter(c, Some(target)))
}

fn format_exact_bytes(bytes: u64) -> String {
    let s = bytes.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    let bytes_arr = s.as_bytes();
    for (i, &b) in bytes_arr.iter().enumerate() {
        if i > 0 && (bytes_arr.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(b as char);
    }
    format!("{out} bytes")
}

fn format_eta(secs: u64) -> String {
    if secs >= 60 {
        format!("{}m {}s left", secs / 60, secs % 60)
    } else {
        format!("~{secs}s left")
    }
}

impl crate::ui::components::dialogs::DialogsView {
    /// Full-bleed tab view for the WizTree-style Disk Usage Analyzer.
    pub fn build_disk_usage_tab_view(
        state: &DiskUsageDialogState,
        view: Entity<crate::app::AppWindow>,
        pane_w: f32,
        pane_h: f32,
    ) -> impl IntoElement {
        let w = pane_w.max(640.0);
        let h = pane_h.max(400.0);
        let header_h = 48.0;
        let legend_h = if !state.extension_stats.is_empty() { 38.0 } else { 0.0 };
        let inspector_h = 58.0;
        let pad_x = 16.0;
        let gap = 12.0;
        let body_h = (h - header_h - legend_h - inspector_h - 24.0).max(200.0);
        let body_w = (w - pad_x * 2.0).max(560.0);

        let (map_w, list_w) = match state.view_mode {
            DiskUsageViewMode::Split => {
                let lw = (body_w * 0.34).clamp(290.0, 430.0);
                let mw = (body_w - lw - gap).max(250.0);
                (mw, lw)
            }
            DiskUsageViewMode::Treemap => (body_w, 0.0),
            DiskUsageViewMode::List => (0.0, body_w),
        };

        let (display_nodes, display_total) = state.display_nodes();
        let rects = if !state.loading && !display_nodes.is_empty() && map_w > 10.0 {
            layout_squarified(display_nodes, map_w, body_h)
        } else {
            Vec::new()
        };

        let active_node = state.active_node();
        let filter_ext = state.filter_extension.as_deref();
        let root_for_ctx = state.root_path.clone();

        // ── Header Command Bar ──
        let v_back = view.clone();
        let v_up = view.clone();
        let v_refresh = view.clone();
        let v_free = view.clone();
        let v_open_root = view.clone();
        let root_for_open = state.root_path.clone();
        let can_back = !state.history.is_empty();
        let can_up = state.root_path.parent().is_some();

        // Clickable breadcrumbs (up to last 4 components, clamped so buttons never overflow)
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
            if crumbs.len() >= 4 {
                break;
            }
        }
        crumbs.reverse();

        let mut crumb_row = div()
            .flex_1()
            .min_w(px(0.0))
            .overflow_hidden()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.0));
        for (i, (label, path)) in crumbs.into_iter().enumerate() {
            if i > 0 {
                crumb_row = crumb_row.child(
                    div()
                        .flex_shrink_0()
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
                    .max_w(px(170.0))
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(5.0))
                    .bg(rgba(0xFFFFFF0Au32))
                    .hover(|s| s.bg(rgba(0xFFFFFF18u32)))
                    .cursor_pointer()
                    .text_size(px(12.0))
                    .font_weight(FontWeight(500.0))
                    .text_color(rgb(0xF0F0F3))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        cx.stop_propagation();
                        let p = p_c.clone();
                        v_c.update(cx, |this, cx| this.open_disk_usage_analyzer(p, cx));
                    })
                    .child(label),
            );
        }

        let mut seg = div()
            .p(px(2.0))
            .rounded(px(6.0))
            .bg(rgba(0xFFFFFF0Au32))
            .border_1()
            .border_color(rgba(0xFFFFFF14u32))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(2.0));
        for (mode, label) in [
            (DiskUsageViewMode::Split, "Split"),
            (DiskUsageViewMode::Treemap, "Treemap"),
            (DiskUsageViewMode::List, "Details"),
        ] {
            let sel = state.view_mode == mode;
            let v_m = view.clone();
            seg = seg.child(
                div()
                    .id(SharedString::from(format!("du-mode-{label}")))
                    .px(px(9.0))
                    .py(px(3.0))
                    .rounded(px(4.0))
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

        let stats_text = if state.loading {
            if let Some(ref prog) = state.progress {
                let sb = prog.scanned_bytes.load(Ordering::Relaxed);
                let sf = prog.scanned_files.load(Ordering::Relaxed);
                format!("Scanning {} · {} files", format_size(sb), sf)
            } else {
                "Scanning…".to_string()
            }
        } else {
            format!(
                "{} · {} files · {} folders · {} ms",
                format_size(display_total),
                state.total_files,
                state.total_folders,
                state.scan_ms
            )
        };

        let mut header_right = div()
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .px(px(9.0))
                    .py(px(4.0))
                    .rounded(px(6.0))
                    .bg(rgba(0x60CDFF1Au32))
                    .text_size(px(11.0))
                    .font_weight(FontWeight(600.0))
                    .text_color(rgb(0x60CDFF))
                    .whitespace_nowrap()
                    .child(stats_text),
            );

        if let Some(free_b) = state.drive_free_bytes
            && free_b > 0
        {
            let free_on = state.show_free_space;
            header_right = header_right.child(
                div()
                    .id("du-toggle-free")
                    .px(px(9.0))
                    .py(px(4.0))
                    .rounded(px(5.0))
                    .bg(if free_on {
                        rgba(0x2A394EFF)
                    } else {
                        rgba(0xFFFFFF0Au32)
                    })
                    .border_1()
                    .border_color(if free_on {
                        rgb(0x60CDFF)
                    } else {
                        rgba(0xFFFFFF14u32)
                    })
                    .hover(|s| s.bg(rgba(0xFFFFFF1Cu32)))
                    .cursor_pointer()
                    .text_size(px(11.0))
                    .text_color(rgb(0xF0F0F3))
                    .whitespace_nowrap()
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        cx.stop_propagation();
                        v_free.update(cx, |this, cx| this.disk_usage_toggle_free_space(cx));
                    })
                    .child(format!("Free Space ({})", format_size(free_b))),
            );
        }

        header_right = header_right.child(seg).child(
            div()
                .id("du-open-root-tab")
                .px(px(9.0))
                .py(px(4.0))
                .rounded(px(5.0))
                .bg(rgba(0xFFFFFF0Cu32))
                .border_1()
                .border_color(rgba(0xFFFFFF14u32))
                .hover(|s| s.bg(rgba(0xFFFFFF1Cu32)))
                .cursor_pointer()
                .text_size(px(11.0))
                .text_color(rgb(0xF0F0F3))
                .whitespace_nowrap()
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    let p = root_for_open.clone();
                    v_open_root.update(cx, |this, cx| {
                        this.open_in_new_tab(crate::core::path_util::FilesPath::new(p), cx);
                    });
                })
                .child("Browse Folder"),
        );

        let header = div()
            .w_full()
            .h(px(header_h))
            .px(px(pad_x))
            .overflow_hidden()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .border_b_1()
            .border_color(rgba(0xFFFFFF12u32))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .id("du-back")
                            .flex_shrink_0()
                            .w(px(28.0))
                            .h(px(28.0))
                            .rounded(px(5.0))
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
                            .flex_shrink_0()
                            .w(px(28.0))
                            .h(px(28.0))
                            .rounded(px(5.0))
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
                            .flex_shrink_0()
                            .w(px(28.0))
                            .h(px(28.0))
                            .rounded(px(5.0))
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
                                v_refresh.update(cx, |this, cx| {
                                    this.disk_usage_force_rescan(cx);
                                });
                            })
                            .child("\u{E72C}"),
                    )
                    .child(crumb_row),
            )
            .child(header_right);

        // ── Extension Color Legend & Filter Chips (pure extension-based coloring) ──
        let legend_bar = if !state.extension_stats.is_empty() {
            let mut chips = div()
                .id("du-legend-bar")
                .w_full()
                .h(px(legend_h))
                .px(px(pad_x))
                .border_b_1()
                .border_color(rgba(0xFFFFFF0Du32))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .overflow_x_scroll();

            let all_sel = state.filter_extension.is_none();
            let v_all = view.clone();
            chips = chips.child(
                div()
                    .id("du-ext-all")
                    .flex_shrink_0()
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(10.0))
                    .bg(if all_sel {
                        rgba(0xFFFFFF22u32)
                    } else {
                        rgba(0xFFFFFF08u32)
                    })
                    .border_1()
                    .border_color(if all_sel {
                        rgba(0xFFFFFF44u32)
                    } else {
                        rgba(0xFFFFFF10u32)
                    })
                    .cursor_pointer()
                    .text_size(px(11.0))
                    .font_weight(if all_sel {
                        FontWeight(600.0)
                    } else {
                        FontWeight(400.0)
                    })
                    .text_color(rgb(0xF0F0F3))
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        cx.stop_propagation();
                        v_all.update(cx, |this, cx| this.disk_usage_set_filter_extension(None, cx));
                    })
                    .child("All Extensions"),
            );

            for stat in state.extension_stats.iter().take(18) {
                let raw = stat.raw_extension.clone();
                let selected = state.filter_extension.as_deref() == Some(raw.as_str());
                let v_c = view.clone();
                chips = chips.child(
                    div()
                        .id(SharedString::from(format!("du-chip-{}", stat.extension)))
                        .flex_shrink_0()
                        .px(px(8.0))
                        .py(px(3.0))
                        .rounded(px(10.0))
                        .bg(if selected {
                            rgba((stat.color_rgba & 0xFFFFFF00) | 0x44)
                        } else {
                            rgba(0xFFFFFF08u32)
                        })
                        .border_1()
                        .border_color(if selected {
                            rgba(stat.color_rgba)
                        } else {
                            rgba(0xFFFFFF10u32)
                        })
                        .hover(|s| s.bg(rgba(0xFFFFFF14u32)))
                        .cursor_pointer()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(5.0))
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.stop_propagation();
                            let next = if selected { None } else { Some(raw.clone()) };
                            v_c.update(cx, |this, cx| {
                                this.disk_usage_set_filter_extension(next, cx);
                            });
                        })
                        .child(
                            div()
                                .w(px(8.0))
                                .h(px(8.0))
                                .rounded(px(4.0))
                                .bg(rgba(stat.color_rgba)),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(rgb(0xF0F0F3))
                                .child(format!("{} · {:.0}%", stat.extension, stat.share * 100.0)),
                        ),
                );
            }
            Some(chips)
        } else {
            None
        };

        // ── Body Row (Left Details Tabs + Right WizTree Treemap Canvas) ──
        let mut body_row = div()
            .flex_1()
            .w_full()
            .px(px(pad_x))
            .py(px(12.0))
            .flex()
            .flex_row()
            .gap(px(gap))
            .min_h(px(0.0));

        if list_w > 10.0 {
            let mut list_panel = div()
                .flex_shrink_0()
                .w(px(list_w))
                .h(px(body_h))
                .rounded(px(8.0))
                .bg(rgba(0xFFFFFF07u32))
                .border_1()
                .border_color(rgba(0xFFFFFF12u32))
                .flex()
                .flex_col()
                .overflow_hidden();

            let mut tab_bar = div()
                .w_full()
                .h(px(34.0))
                .px(px(6.0))
                .border_b_1()
                .border_color(rgba(0xFFFFFF10u32))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0));
            for (tab, label) in [
                (DiskUsageListTab::Folders, "Folders"),
                (DiskUsageListTab::TopFiles, "Top Files"),
                (DiskUsageListTab::FileTypes, "File Types"),
            ] {
                let sel = state.list_tab == tab;
                let v_t = view.clone();
                tab_bar = tab_bar.child(
                    div()
                        .id(SharedString::from(format!("du-ltab-{label}")))
                        .px(px(9.0))
                        .py(px(4.0))
                        .rounded(px(5.0))
                        .bg(if sel {
                            rgba(0xFFFFFF18u32)
                        } else {
                            rgba(0x00000000u32)
                        })
                        .hover(|s| s.bg(rgba(0xFFFFFF10u32)))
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
                            rgba(0xFFFFFFA0u32)
                        })
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.stop_propagation();
                            v_t.update(cx, |this, cx| this.disk_usage_set_list_tab(tab, cx));
                        })
                        .child(label),
                );
            }
            list_panel = list_panel.child(tab_bar);

            let mut scroll_list = div()
                .id("du-ranked-list")
                .flex_1()
                .w_full()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .p(px(6.0))
                .gap(px(4.0));

            match state.list_tab {
                DiskUsageListTab::Folders => {
                    let max_size = state.nodes.first().map(|n| n.size).unwrap_or(1).max(1);
                    for (idx, node) in state.nodes.iter().take(300).enumerate() {
                        if !node_matches_ext_filter(node, filter_ext) {
                            continue;
                        }
                        let pct_of_max = (node.size as f32 / max_size as f32).clamp(0.02, 1.0);
                        let share_pct = node.share * 100.0;
                        let bar_color = node.color_rgba;
                        let is_dir = node.is_dir;
                        let is_multi_sel = state.selected_paths.contains(&node.path);
                        let p_click = node.path.clone();
                        let p_rclick = node.path.clone();
                        let p_trash = node.path.clone();
                        let root_rc = root_for_ctx.clone();
                        let v_row = view.clone();
                        let v_rclick = view.clone();
                        let v_hover = view.clone();
                        let v_trash = view.clone();
                        let node_hover = node.clone();
                        let node_toggle = node.clone();
                        let is_active = state.hovered_index == Some(idx)
                            || state.selected_index == Some(idx)
                            || is_multi_sel;

                        let sub_meta = if is_dir {
                            format!("{:.1}% · {} files", share_pct, node.file_count)
                        } else if !node.extension.is_empty() {
                            format!("{:.1}% · .{}", share_pct, node.extension)
                        } else {
                            format!("{:.1}%", share_pct)
                        };

                        scroll_list = scroll_list.child(
                            div()
                                .id(SharedString::from(format!("du-row-{idx}")))
                                .w_full()
                                .px(px(9.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(if is_active {
                                    rgba(0x60CDFF22u32)
                                } else {
                                    rgba(0xFFFFFF04u32)
                                })
                                .border_1()
                                .border_color(if is_multi_sel {
                                    rgb(0x60CDFF)
                                } else {
                                    rgba(0x00000000u32)
                                })
                                .hover(|s| s.bg(rgba(0xFFFFFF12u32)))
                                .cursor_pointer()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .on_hover(move |hovered, _, cx| {
                                    if *hovered {
                                        let nh = node_hover.clone();
                                        v_hover.update(cx, |this, cx| {
                                            this.disk_usage_hover_item(Some(idx), Some(nh), cx);
                                        });
                                    }
                                })
                                .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
                                    cx.stop_propagation();
                                    let p = p_click.clone();
                                    let ctrl = ev.modifiers.control;
                                    let nt = node_toggle.clone();
                                    v_row.update(cx, |this, cx| {
                                        if ctrl {
                                            this.disk_usage_toggle_select_path(p, nt, cx);
                                        } else if is_dir {
                                            this.open_disk_usage_analyzer(p, cx);
                                        } else {
                                            this.disk_usage_select_index(idx, cx);
                                        }
                                    });
                                })
                                .on_mouse_down(MouseButton::Right, move |ev, window, cx| {
                                    cx.stop_propagation();
                                    let p = p_rclick.clone();
                                    let root = root_rc.clone();
                                    v_rclick.update(cx, |this, cx| {
                                        let paths = if let Some(ref du) = this.state.disk_usage
                                            && du.selected_paths.contains(&p)
                                            && du.selected_paths.len() > 1
                                        {
                                            du.selected_paths.iter().cloned().collect()
                                        } else {
                                            this.disk_usage_select_index(idx, cx);
                                            vec![p]
                                        };
                                        this.show_context_menu_for_paths(
                                            paths,
                                            root,
                                            ev.position,
                                            window,
                                            cx,
                                        );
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
                                                .overflow_hidden()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .gap(px(6.0))
                                                .child(
                                                    div()
                                                        .w(px(8.0))
                                                        .h(px(8.0))
                                                        .flex_shrink_0()
                                                        .rounded(px(2.0))
                                                        .bg(rgba(bar_color)),
                                                )
                                                .child(
                                                    div()
                                                        .flex_shrink_0()
                                                        .text_size(px(12.0))
                                                        .font_family(UiConstants::FONT_ICONS)
                                                        .text_color(if is_dir {
                                                            rgb(0xFCCB45)
                                                        } else {
                                                            rgba(bar_color)
                                                        })
                                                        .child(if is_dir {
                                                            "\u{E8B7}"
                                                        } else {
                                                            "\u{E8A5}"
                                                        }),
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
                                                .gap(px(6.0))
                                                .child(
                                                    div()
                                                        .text_size(px(11.0))
                                                        .font_weight(FontWeight(600.0))
                                                        .text_color(rgb(0xF0F0F3))
                                                        .child(format_size(node.size)),
                                                )
                                                .child(
                                                    div()
                                                        .id(SharedString::from(format!(
                                                            "du-trash-{idx}"
                                                        )))
                                                        .w(px(20.0))
                                                        .h(px(20.0))
                                                        .rounded(px(4.0))
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .hover(|s| s.bg(rgba(0xE8112355u32)))
                                                        .font_family(UiConstants::FONT_ICONS)
                                                        .text_size(px(10.5))
                                                        .text_color(rgba(0xFFFFFF80u32))
                                                        .on_mouse_down(
                                                            MouseButton::Left,
                                                            move |_, _, cx| {
                                                                cx.stop_propagation();
                                                                let p = p_trash.clone();
                                                                v_trash.update(cx, |this, cx| {
                                                                    this.disk_usage_trash_item(
                                                                        p, cx,
                                                                    );
                                                                });
                                                            },
                                                        )
                                                        .child("\u{E74D}"),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .flex_1()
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
                                        )
                                        .child(
                                            div()
                                                .flex_shrink_0()
                                                .text_size(px(10.0))
                                                .text_color(rgba(0xFFFFFF78u32))
                                                .child(sub_meta),
                                        ),
                                ),
                        );
                    }
                }
                DiskUsageListTab::TopFiles => {
                    let max_size = state
                        .largest_files
                        .first()
                        .map(|n| n.size)
                        .unwrap_or(1)
                        .max(1);
                    for (idx, file) in state.largest_files.iter().enumerate() {
                        if !node_matches_ext_filter(file, filter_ext) {
                            continue;
                        }
                        let pct = (file.size as f32 / max_size as f32).clamp(0.02, 1.0);
                        let color = file.color_rgba;
                        let is_multi_sel = state.selected_paths.contains(&file.path);
                        let v_hover = view.clone();
                        let v_click = view.clone();
                        let v_rclick = view.clone();
                        let node_h = file.clone();
                        let node_c = file.clone();
                        let node_rc = file.clone();
                        let p_rc = file.path.clone();
                        let root_rc = root_for_ctx.clone();
                        let parent_str = file
                            .path
                            .parent()
                            .map(|p| p.to_string_lossy().into_owned())
                            .unwrap_or_default();

                        scroll_list = scroll_list.child(
                            div()
                                .id(SharedString::from(format!("du-top-{idx}")))
                                .w_full()
                                .px(px(9.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(if is_multi_sel {
                                    rgba(0x60CDFF22u32)
                                } else {
                                    rgba(0xFFFFFF04u32)
                                })
                                .border_1()
                                .border_color(if is_multi_sel {
                                    rgb(0x60CDFF)
                                } else {
                                    rgba(0x00000000u32)
                                })
                                .hover(|s| s.bg(rgba(0xFFFFFF12u32)))
                                .cursor_pointer()
                                .flex()
                                .flex_col()
                                .gap(px(3.0))
                                .on_hover(move |hovered, _, cx| {
                                    if *hovered {
                                        let nh = node_h.clone();
                                        v_hover.update(cx, |this, cx| {
                                            this.disk_usage_hover_item(None, Some(nh), cx);
                                        });
                                    }
                                })
                                .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
                                    cx.stop_propagation();
                                    let nc = node_c.clone();
                                    let ctrl = ev.modifiers.control;
                                    v_click.update(cx, |this, cx| {
                                        if ctrl {
                                            let p = nc.path.clone();
                                            this.disk_usage_toggle_select_path(p, nc, cx);
                                        } else {
                                            this.disk_usage_select_node(nc, cx);
                                        }
                                    });
                                })
                                .on_mouse_down(MouseButton::Right, move |ev, window, cx| {
                                    cx.stop_propagation();
                                    let p = p_rc.clone();
                                    let nr = node_rc.clone();
                                    let root = root_rc.clone();
                                    v_rclick.update(cx, |this, cx| {
                                        let paths = if let Some(ref du) = this.state.disk_usage
                                            && du.selected_paths.contains(&p)
                                            && du.selected_paths.len() > 1
                                        {
                                            du.selected_paths.iter().cloned().collect()
                                        } else {
                                            this.disk_usage_select_node(nr, cx);
                                            vec![p]
                                        };
                                        this.show_context_menu_for_paths(
                                            paths,
                                            root,
                                            ev.position,
                                            window,
                                            cx,
                                        );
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
                                                .overflow_hidden()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .gap(px(6.0))
                                                .child(
                                                    div()
                                                        .flex_shrink_0()
                                                        .px(px(4.0))
                                                        .py(px(1.0))
                                                        .rounded(px(3.0))
                                                        .bg(rgba(color))
                                                        .text_size(px(9.5))
                                                        .font_weight(FontWeight(700.0))
                                                        .text_color(rgb(0xFFFFFF))
                                                        .child(if file.extension.is_empty() {
                                                            "FILE".to_string()
                                                        } else {
                                                            file.extension.to_ascii_uppercase()
                                                        }),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.5))
                                                        .text_color(rgb(0xF0F0F3))
                                                        .overflow_hidden()
                                                        .whitespace_nowrap()
                                                        .text_ellipsis()
                                                        .child(file.name.clone()),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex_shrink_0()
                                                .text_size(px(11.0))
                                                .font_weight(FontWeight(600.0))
                                                .text_color(rgb(0xF0F0F3))
                                                .child(format_size(file.size)),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.0))
                                        .text_color(rgba(0xFFFFFF66u32))
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .child(parent_str),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .h(px(3.0))
                                        .rounded(px(1.5))
                                        .bg(rgba(0xFFFFFF10u32))
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .h_full()
                                                .w(relative(pct))
                                                .rounded(px(1.5))
                                                .bg(rgba(color)),
                                        ),
                                ),
                        );
                    }
                }
                DiskUsageListTab::FileTypes => {
                    let max_bytes = state
                        .extension_stats
                        .first()
                        .map(|s| s.total_bytes)
                        .unwrap_or(1)
                        .max(1);
                    for (idx, ext) in state.extension_stats.iter().enumerate() {
                        let pct = (ext.total_bytes as f32 / max_bytes as f32).clamp(0.02, 1.0);
                        let color = ext.color_rgba;
                        let raw_ext = ext.raw_extension.clone();
                        let selected = state.filter_extension.as_deref() == Some(raw_ext.as_str());
                        let v_f = view.clone();
                        scroll_list = scroll_list.child(
                            div()
                                .id(SharedString::from(format!("du-ext-{idx}")))
                                .w_full()
                                .px(px(9.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(if selected {
                                    rgba((color & 0xFFFFFF00) | 0x33)
                                } else {
                                    rgba(0xFFFFFF04u32)
                                })
                                .hover(|s| s.bg(rgba(0xFFFFFF12u32)))
                                .cursor_pointer()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    cx.stop_propagation();
                                    let next = if selected {
                                        None
                                    } else {
                                        Some(raw_ext.clone())
                                    };
                                    v_f.update(cx, |this, cx| {
                                        this.disk_usage_set_filter_extension(next, cx);
                                    });
                                })
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .gap(px(7.0))
                                                .child(
                                                    div()
                                                        .w(px(10.0))
                                                        .h(px(10.0))
                                                        .rounded(px(3.0))
                                                        .bg(rgba(color)),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(12.0))
                                                        .font_weight(FontWeight(600.0))
                                                        .text_color(rgb(0xF0F0F3))
                                                        .child(ext.extension.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(10.5))
                                                        .text_color(rgba(0xFFFFFF66u32))
                                                        .child(format!("{} files", ext.file_count)),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .gap(px(6.0))
                                                .child(
                                                    div()
                                                        .text_size(px(10.5))
                                                        .text_color(rgba(0xFFFFFF78u32))
                                                        .child(format!("{:.1}%", ext.share * 100.0)),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.5))
                                                        .font_weight(FontWeight(600.0))
                                                        .text_color(rgb(0xF0F0F3))
                                                        .child(format_size(ext.total_bytes)),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .h(px(3.5))
                                        .rounded(px(2.0))
                                        .bg(rgba(0xFFFFFF10u32))
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .h_full()
                                                .w(relative(pct))
                                                .rounded(px(2.0))
                                                .bg(rgba(color)),
                                        ),
                                ),
                        );
                    }
                }
            }

            list_panel = list_panel.child(scroll_list);
            body_row = body_row.child(list_panel);
        }

        // ── WizTree-style Nested Squarified Treemap Canvas ──
        if map_w > 10.0 {
            let v_canvas_leave = view.clone();
            let mut map_canvas = div()
                .id("du-map-canvas")
                .flex_shrink_0()
                .relative()
                .w(px(map_w))
                .h(px(body_h))
                .rounded(px(8.0))
                .bg(rgba(0x0B0C10CCu32))
                .border_1()
                .border_color(rgba(0xFFFFFF14u32))
                .overflow_hidden()
                .on_hover(move |hovered, _, cx| {
                    if !*hovered {
                        v_canvas_leave.update(cx, |this, cx| {
                            this.disk_usage_hover_item(None, None, cx);
                        });
                    }
                });

            if state.loading {
                let (frac, live_line, eta_line, cur_sub) = if let Some(ref prog) = state.progress {
                    let sb = prog.scanned_bytes.load(Ordering::Relaxed);
                    let sf = prog.scanned_files.load(Ordering::Relaxed);
                    let sd = prog.scanned_folders.load(Ordering::Relaxed);
                    let elapsed = prog.started_at.elapsed().as_secs_f64().max(0.1);
                    let rate = (sf as f64 / elapsed) as u64;
                    let est_str = if prog.estimated_total_bytes > 0 {
                        format!(" / ~{}", format_size(prog.estimated_total_bytes))
                    } else {
                        String::new()
                    };
                    let eta = prog
                        .eta_seconds()
                        .map(format_eta)
                        .unwrap_or_else(|| "Estimating time…".to_string());
                    let cp = prog.current_path.lock().clone();
                    (
                        prog.fraction(),
                        format!(
                            "{}{est_str} · {sf} files · {sd} folders · {rate} files/s",
                            format_size(sb)
                        ),
                        eta,
                        cp,
                    )
                } else {
                    (None, "Starting parallel scan…".to_string(), String::new(), String::new())
                };

                let bar_fill_ratio = frac.unwrap_or(0.35);
                map_canvas = map_canvas.child(
                    div()
                        .w_full()
                        .h_full()
                        .px(px(40.0))
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(10.0))
                        .child(
                            div()
                                .text_size(px(28.0))
                                .font_family(UiConstants::FONT_ICONS)
                                .text_color(rgb(0x60CDFF))
                                .child("\u{E9D2}"),
                        )
                        .child(
                            div()
                                .text_size(px(13.5))
                                .font_weight(FontWeight(600.0))
                                .text_color(rgb(0xF0F0F3))
                                .child(format!(
                                    "Scanning {}{}",
                                    state.root_path.to_string_lossy(),
                                    if let Some(f) = frac {
                                        format!(" · {:.0}%", f * 100.0)
                                    } else {
                                        String::new()
                                    }
                                )),
                        )
                        .child(
                            div()
                                .w(px(360.0))
                                .h(px(6.0))
                                .rounded(px(3.0))
                                .bg(rgba(0xFFFFFF18u32))
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h_full()
                                        .w(relative(bar_fill_ratio))
                                        .rounded(px(3.0))
                                        .bg(rgb(0x60CDFF)),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(rgba(0xFFFFFFBBu32))
                                .child(live_line),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(rgba(0xFFFFFF78u32))
                                .child(if cur_sub.is_empty() {
                                    eta_line
                                } else {
                                    format!("{eta_line} · {cur_sub}")
                                }),
                        ),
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
                    let gap_px = if r.w < 14.0 || r.h < 14.0 { 0.5 } else { 1.5 };
                    let rw = (r.w - gap_px).max(1.0);
                    let rh = (r.h - gap_px).max(1.0);
                    let is_free = r.node.is_free_space;
                    let is_multi_sel = !is_free && state.selected_paths.contains(&r.node.path);
                    let is_active = state.hovered_index == Some(idx)
                        || state.selected_index == Some(idx)
                        || is_multi_sel;
                    let is_dimmed = !node_matches_ext_filter(&r.node, filter_ext);
                    let fill = r.node.color_rgba;
                    let node_path = r.node.path.clone();
                    let p_rclick = r.node.path.clone();
                    let root_rc = root_for_ctx.clone();
                    let is_dir = r.node.is_dir;
                    let v_click = view.clone();
                    let v_rclick = view.clone();
                    let v_hover = view.clone();
                    let node_hover = r.node.clone();
                    let node_toggle = r.node.clone();
                    let show_nested =
                        is_dir && rw >= 48.0 && rh >= 36.0 && !r.node.children.is_empty();
                    let header_band_h = if show_nested {
                        if rh < 60.0 { 16.0 } else { 20.0 }
                    } else {
                        0.0
                    };

                    let mut tile = div()
                        .id(SharedString::from(format!("du-tile-{idx}")))
                        .absolute()
                        .left(px(r.x + gap_px * 0.5))
                        .top(px(r.y + gap_px * 0.5))
                        .w(px(rw))
                        .h(px(rh))
                        .rounded(px(if rw < 10.0 || rh < 10.0 { 1.0 } else { 3.5 }))
                        .bg(rgba(fill))
                        .opacity(if is_dimmed { 0.18 } else { 1.0 })
                        .border(px(if is_multi_sel || is_active {
                            1.8
                        } else if rw < 10.0 || rh < 10.0 {
                            0.5
                        } else {
                            1.0
                        }))
                        .border_color(if is_multi_sel {
                            rgb(0x60CDFF)
                        } else if is_active {
                            rgb(0xFFFFFF)
                        } else {
                            rgba(0x00000055u32)
                        })
                        .overflow_hidden()
                        .cursor_pointer()
                        .on_hover(move |hovered, _, cx| {
                            if *hovered {
                                let nh = node_hover.clone();
                                v_hover.update(cx, |this, cx| {
                                    this.disk_usage_hover_item(Some(idx), Some(nh), cx);
                                });
                            }
                        })
                        .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
                            cx.stop_propagation();
                            if is_free {
                                return;
                            }
                            let p = node_path.clone();
                            let ctrl = ev.modifiers.control;
                            let nt = node_toggle.clone();
                            v_click.update(cx, |this, cx| {
                                if ctrl {
                                    this.disk_usage_toggle_select_path(p, nt, cx);
                                } else if is_dir {
                                    this.open_disk_usage_analyzer(p, cx);
                                } else {
                                    this.disk_usage_select_index(idx, cx);
                                }
                            });
                        })
                        .on_mouse_down(MouseButton::Right, move |ev, window, cx| {
                            cx.stop_propagation();
                            if is_free {
                                return;
                            }
                            let p = p_rclick.clone();
                            let root = root_rc.clone();
                            v_rclick.update(cx, |this, cx| {
                                let paths = if let Some(ref du) = this.state.disk_usage
                                    && du.selected_paths.contains(&p)
                                    && du.selected_paths.len() > 1
                                {
                                    du.selected_paths.iter().cloned().collect()
                                } else {
                                    this.disk_usage_select_index(idx, cx);
                                    vec![p]
                                };
                                this.show_context_menu_for_paths(
                                    paths,
                                    root,
                                    ev.position,
                                    window,
                                    cx,
                                );
                            });
                        });

                    if show_nested {
                        let v_hdr_hover = view.clone();
                        let nh_hdr = r.node.clone();
                        tile = tile.child(
                            div()
                                .id(SharedString::from(format!("du-hdr-{idx}")))
                                .w_full()
                                .h(px(header_band_h))
                                .px(px(5.0))
                                .bg(rgba(0x00000050u32))
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(4.0))
                                .on_hover(move |hovered, _, cx| {
                                    if *hovered {
                                        let nh = nh_hdr.clone();
                                        v_hdr_hover.update(cx, |this, cx| {
                                            this.disk_usage_hover_item(Some(idx), Some(nh), cx);
                                        });
                                    }
                                })
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .text_size(px(if rh < 60.0 { 9.5 } else { 10.5 }))
                                        .font_weight(FontWeight(600.0))
                                        .text_color(rgb(0xFFFFFF))
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .child(format!("\u{E8B7} {}", r.node.name)),
                                )
                                .children(if rw >= 96.0 {
                                    vec![div()
                                        .flex_shrink_0()
                                        .text_size(px(9.5))
                                        .text_color(rgba(0xFFFFFFCCu32))
                                        .child(format_size(r.node.size))
                                        .into_any_element()]
                                } else {
                                    vec![]
                                }),
                        );

                        let inner_w = (rw - 2.0).max(1.0);
                        let inner_h = (rh - header_band_h - 1.5).max(1.0);
                        let sub_rects =
                            layout_squarified(r.node.children.clone(), inner_w, inner_h);
                        let mut sub_container = div()
                            .relative()
                            .w(px(inner_w))
                            .h(px(inner_h))
                            .ml(px(1.0))
                            .mt(px(0.5));
                        for (si, sr) in sub_rects.iter().enumerate() {
                            let sgap = if sr.w < 10.0 || sr.h < 10.0 { 0.5 } else { 1.0 };
                            let sw = (sr.w - sgap).max(1.0);
                            let sh = (sr.h - sgap).max(1.0);
                            let s_dim = !node_matches_ext_filter(&sr.node, filter_ext);
                            let s_multi = state.selected_paths.contains(&sr.node.path);
                            let s_color = sr.node.color_rgba;
                            let v_sh = view.clone();
                            let v_sclick = view.clone();
                            let v_srclick = view.clone();
                            let sn_h = sr.node.clone();
                            let sn_leave_path = sr.node.path.clone();
                            let parent_fallback = r.node.clone();
                            let sn_click = sr.node.clone();
                            let sp_rclick = sr.node.path.clone();
                            let s_is_dir = sr.node.is_dir;
                            let root_src = root_for_ctx.clone();

                            let mut sub_tile = div()
                                .id(SharedString::from(format!("du-sub-{idx}-{si}")))
                                .absolute()
                                .left(px(sr.x + sgap * 0.5))
                                .top(px(sr.y + sgap * 0.5))
                                .w(px(sw))
                                .h(px(sh))
                                .rounded(px(if sw < 8.0 || sh < 8.0 { 0.5 } else { 2.0 }))
                                .bg(rgba(s_color))
                                .opacity(if s_dim { 0.16 } else { 0.96 })
                                .border(px(if s_multi { 1.5 } else { 0.5 }))
                                .border_color(if s_multi {
                                    rgb(0x60CDFF)
                                } else {
                                    rgba(0xFFFFFF20u32)
                                })
                                .overflow_hidden()
                                .hover(|s| s.border_color(rgb(0xFFFFFF)))
                                .on_hover(move |hovered, _, cx| {
                                    if *hovered {
                                        let nh = sn_h.clone();
                                        v_sh.update(cx, |this, cx| {
                                            this.disk_usage_hover_item(Some(idx), Some(nh), cx);
                                        });
                                    } else {
                                        let lp = sn_leave_path.clone();
                                        let pf = parent_fallback.clone();
                                        v_sh.update(cx, |this, cx| {
                                            this.disk_usage_hover_leave_child(&lp, idx, pf, cx);
                                        });
                                    }
                                })
                                .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
                                    cx.stop_propagation();
                                    let nc = sn_click.clone();
                                    let ctrl = ev.modifiers.control;
                                    v_sclick.update(cx, |this, cx| {
                                        if ctrl {
                                            let p = nc.path.clone();
                                            this.disk_usage_toggle_select_path(p, nc, cx);
                                        } else if s_is_dir {
                                            this.open_disk_usage_analyzer(nc.path, cx);
                                        } else {
                                            this.disk_usage_select_node(nc, cx);
                                        }
                                    });
                                })
                                .on_mouse_down(MouseButton::Right, move |ev, window, cx| {
                                    cx.stop_propagation();
                                    let p = sp_rclick.clone();
                                    let root = root_src.clone();
                                    v_srclick.update(cx, |this, cx| {
                                        let paths = if let Some(ref du) = this.state.disk_usage
                                            && du.selected_paths.contains(&p)
                                            && du.selected_paths.len() > 1
                                        {
                                            du.selected_paths.iter().cloned().collect()
                                        } else {
                                            vec![p]
                                        };
                                        this.show_context_menu_for_paths(
                                            paths,
                                            root,
                                            ev.position,
                                            window,
                                            cx,
                                        );
                                    });
                                });
                            if sw >= 42.0 && sh >= 18.0 {
                                sub_tile = sub_tile.child(
                                    div()
                                        .w_full()
                                        .h_full()
                                        .px(px(3.5))
                                        .py(px(1.5))
                                        .text_size(px(9.5))
                                        .font_weight(FontWeight(600.0))
                                        .text_color(rgb(0xFFFFFF))
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .child(sr.node.name.clone()),
                                );
                            }
                            sub_container = sub_container.child(sub_tile);
                        }
                        tile = tile.child(sub_container);
                    } else if rw >= 36.0 && rh >= 20.0 {
                        let mut inner = div()
                            .w_full()
                            .h_full()
                            .px(px(5.0))
                            .py(px(3.0))
                            .flex()
                            .flex_col()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .font_weight(FontWeight(600.0))
                                    .text_color(rgb(0xFFFFFF))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .child(r.node.name.clone()),
                            );
                        if rw >= 58.0 && rh >= 36.0 {
                            inner = inner.child(
                                div()
                                    .text_size(px(9.5))
                                    .text_color(rgba(0xFFFFFFD8u32))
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

        // ── Bottom Hover / Selected / Multi-Select Details Inspector Bar ──
        let multi_count = state.selected_paths.len();
        let (inspector_left, inspector_actions) = if multi_count > 1 && state.hovered_node.is_none() {
            let sel_bytes = state.selected_total_bytes();
            let paths_copy: Vec<String> = state
                .selected_paths
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect();
            let paths_trash: Vec<PathBuf> = state.selected_paths.iter().cloned().collect();
            let v_copy = view.clone();
            let v_trash = view.clone();
            let v_clear = view.clone();

            let left = div()
                .flex_1()
                .min_w(px(0.0))
                .overflow_hidden()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(
                    div()
                        .w(px(10.0))
                        .h(px(28.0))
                        .flex_shrink_0()
                        .rounded(px(3.0))
                        .bg(rgb(0x60CDFF)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight(600.0))
                                .text_color(rgb(0xFFFFFF))
                                .child(format!(
                                    "{multi_count} items selected · {} ({})",
                                    format_size(sel_bytes),
                                    format_exact_bytes(sel_bytes)
                                )),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(rgba(0xFFFFFF88u32))
                                .child("Right-click any selected item for combined context menu, or Ctrl+Click to toggle."),
                        ),
                );

            let actions = div()
                .flex_shrink_0()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .id("du-copy-multi")
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded(px(5.0))
                        .bg(rgba(0xFFFFFF10u32))
                        .hover(|s| s.bg(rgba(0xFFFFFF1Cu32)))
                        .cursor_pointer()
                        .text_size(px(11.5))
                        .text_color(rgb(0xF0F0F3))
                        .whitespace_nowrap()
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.stop_propagation();
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                paths_copy.join("\r\n"),
                            ));
                            v_copy.update(cx, |this, cx| {
                                this.push_toast(
                                    format!("Copied {} path(s)", paths_copy.len()),
                                    crate::ui::components::status_center::ToastSeverity::Info,
                                    cx,
                                );
                            });
                        })
                        .child("Copy Paths"),
                )
                .child(
                    div()
                        .id("du-trash-multi")
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded(px(5.0))
                        .bg(rgba(0xE8112333u32))
                        .hover(|s| s.bg(rgba(0xE8112355u32)))
                        .cursor_pointer()
                        .text_size(px(11.5))
                        .text_color(rgb(0xFF99A4))
                        .whitespace_nowrap()
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.stop_propagation();
                            let ps = paths_trash.clone();
                            v_trash.update(cx, |this, cx| this.disk_usage_trash_paths(ps, cx));
                        })
                        .child("Trash All"),
                )
                .child(
                    div()
                        .id("du-clear-multi")
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded(px(5.0))
                        .bg(rgba(0xFFFFFF0Au32))
                        .hover(|s| s.bg(rgba(0xFFFFFF18u32)))
                        .cursor_pointer()
                        .text_size(px(11.5))
                        .text_color(rgba(0xFFFFFFAAu32))
                        .whitespace_nowrap()
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.stop_propagation();
                            v_clear.update(cx, |this, cx| this.disk_usage_clear_selection(cx));
                        })
                        .child("Clear"),
                );

            (left, actions)
        } else {
            let mut actions = div()
                .flex_shrink_0()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0));
            if let Some(node) = active_node
                && !node.is_free_space
            {
                let p_open = node.path.clone();
                let p_copy = node.path.clone();
                let p_trash = node.path.clone();
                let is_dir = node.is_dir;
                let v_open = view.clone();
                let v_copy = view.clone();
                let v_trash = view.clone();
                actions = actions
                    .child(
                        div()
                            .id("du-open-selected")
                            .px(px(10.0))
                            .py(px(5.0))
                            .rounded(px(5.0))
                            .bg(rgba(0xFFFFFF14u32))
                            .hover(|s| s.bg(rgba(0xFFFFFF22u32)))
                            .cursor_pointer()
                            .text_size(px(11.5))
                            .text_color(rgb(0xF0F0F3))
                            .whitespace_nowrap()
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                cx.stop_propagation();
                                let p = p_open.clone();
                                v_open.update(cx, |this, cx| {
                                    if is_dir {
                                        this.open_in_new_tab(
                                            crate::core::path_util::FilesPath::new(p),
                                            cx,
                                        );
                                    } else {
                                        crate::storage::preview_service::open_file_cross_platform(
                                            &p,
                                        );
                                    }
                                });
                            })
                            .child(if is_dir { "Open in Tab" } else { "Open File" }),
                    )
                    .child(
                        div()
                            .id("du-copy-selected")
                            .px(px(10.0))
                            .py(px(5.0))
                            .rounded(px(5.0))
                            .bg(rgba(0xFFFFFF10u32))
                            .hover(|s| s.bg(rgba(0xFFFFFF1Cu32)))
                            .cursor_pointer()
                            .text_size(px(11.5))
                            .text_color(rgb(0xF0F0F3))
                            .whitespace_nowrap()
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                cx.stop_propagation();
                                let p = p_copy.to_string_lossy().into_owned();
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(p));
                                v_copy.update(cx, |this, cx| {
                                    this.push_toast(
                                        "Copied path to clipboard",
                                        crate::ui::components::status_center::ToastSeverity::Info,
                                        cx,
                                    );
                                });
                            })
                            .child("Copy Path"),
                    )
                    .child(
                        div()
                            .id("du-trash-selected")
                            .px(px(10.0))
                            .py(px(5.0))
                            .rounded(px(5.0))
                            .bg(rgba(0xE8112333u32))
                            .hover(|s| s.bg(rgba(0xE8112355u32)))
                            .cursor_pointer()
                            .text_size(px(11.5))
                            .text_color(rgb(0xFF99A4))
                            .whitespace_nowrap()
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                cx.stop_propagation();
                                let p = p_trash.clone();
                                v_trash.update(cx, |this, cx| this.disk_usage_trash_item(p, cx));
                            })
                            .child("Trash"),
                    );
            }

            let left = match active_node {
                Some(n) => {
                    let badge_color = n.color_rgba;
                    let count_info = if n.is_free_space {
                        " · Available space on drive".to_string()
                    } else if n.is_dir {
                        format!(" · {} files, {} folders", n.file_count, n.folder_count)
                    } else if !n.extension.is_empty() {
                        format!(" · .{}", n.extension)
                    } else {
                        String::new()
                    };
                    let mod_info = n
                        .modified
                        .map(|m| format!(" · Modified {}", format_system_time(Some(m))))
                        .unwrap_or_default();
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            div()
                                .w(px(10.0))
                                .h(px(28.0))
                                .flex_shrink_0()
                                .rounded(px(3.0))
                                .bg(rgba(badge_color)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .overflow_hidden()
                                .flex()
                                .flex_col()
                                .gap(px(1.0))
                                .child(
                                    div()
                                        .w_full()
                                        .min_w(px(0.0))
                                        .overflow_hidden()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w(px(0.0))
                                                .text_size(px(12.5))
                                                .font_weight(FontWeight(600.0))
                                                .text_color(rgb(0xFFFFFF))
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .text_ellipsis()
                                                .child(n.name.clone()),
                                        )
                                        .child(
                                            div()
                                                .flex_shrink_0()
                                                .text_size(px(11.5))
                                                .font_weight(FontWeight(600.0))
                                                .text_color(rgb(0x60CDFF))
                                                .whitespace_nowrap()
                                                .child(format!(
                                                    "{} ({}) · {:.1}%",
                                                    format_size(n.size),
                                                    format_exact_bytes(n.size),
                                                    n.share * 100.0
                                                )),
                                        ),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .text_size(px(10.5))
                                        .text_color(rgba(0xFFFFFF88u32))
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .child(format!(
                                            "{}{}{}",
                                            n.path.to_string_lossy(),
                                            count_info,
                                            mod_info
                                        )),
                                ),
                        )
                }
                None => div()
                    .flex_1()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .text_size(px(11.5))
                    .text_color(rgba(0xFFFFFF88u32))
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(
                        "Hover any block to inspect · Ctrl+Click to multi-select · Right-click for context menu · Click a folder to drill in.",
                    ),
            };
            (left, actions)
        };

        let inspector = div()
            .w_full()
            .h(px(inspector_h))
            .px(px(pad_x))
            .overflow_hidden()
            .border_t_1()
            .border_color(rgba(0xFFFFFF12u32))
            .bg(rgba(0x00000028u32))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(inspector_left)
            .child(inspector_actions);

        let mut root = div()
            .w_full()
            .h_full()
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(header);
        if let Some(leg) = legend_bar {
            root = root.child(leg);
        }
        root.child(body_row).child(inspector)
    }

    /// Legacy modal entry point kept for `DialogType::DiskUsage` compatibility.
    pub fn build_disk_usage_dialog(
        state: &DiskUsageDialogState,
        view: Entity<crate::app::AppWindow>,
        win_w: f32,
        win_h: f32,
    ) -> impl IntoElement {
        let modal_w = (win_w * 0.9).clamp(800.0, 1480.0);
        let modal_h = (win_h * 0.86).clamp(540.0, 940.0);
        div()
            .w_full()
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(modal_w))
                    .h(px(modal_h))
                    .rounded(px(10.0))
                    .bg(rgba(0x1E1E22F2u32))
                    .border_1()
                    .border_color(rgba(0xFFFFFF1Cu32))
                    .overflow_hidden()
                    .shadow_lg()
                    .child(Self::build_disk_usage_tab_view(state, view, modal_w, modal_h)),
            )
    }
}
