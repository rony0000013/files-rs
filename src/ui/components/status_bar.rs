//! Bottom Status Bar (`StatusBar.xaml` in `Files-community` Unibody Design)
//!
//! Layout (`32px` height, integrated into the bottom of the `ModernShellPage` rounded card):
//! - **LEFT (`Spacing="8"`, `TextFillColorSecondaryBrush`)**:
//!   - `DirectoryItemCount` (`"X items"` or `"X item"`)
//!   - `1px × 18px` vertical divider + `SelectedItemsCountString` (`"Y items selected"`) when items are selected
//!   - `1px × 18px` vertical divider + `ItemSize` (`"Z MB"`) when selection size is available
//! - **RIGHT (`Spacing="4"`, subtle transparent command buttons)**:
//!   - Git Sync button (`\u{E895}` + sync status) + `1px × 18px` divider + Git Branch button (`\u{E8AD}` + branch name)
//!   - `Open in Terminal / IDE` button
//!   - Subtle zoom level button (`100%`)

use crate::app::AppState;
use crate::ui::constants::UiConstants;
use gpui::prelude::FluentBuilder;
use gpui::*;

/// Status bar state — tracks directory & drive telemetry.
#[derive(Debug, Clone, Default)]
pub struct StatusBarState {
    /// Total items in current directory
    pub total_count: usize,
    /// Number of folders
    pub folder_count: usize,
    /// Number of files
    pub file_count: usize,
    /// Number of selected items
    pub selected_count: usize,
    /// Total size of selected files (in bytes)
    pub selected_size_bytes: u64,
    /// Free bytes on the current drive
    pub free_bytes: u64,
    /// Total bytes on the current drive
    pub total_bytes: u64,
    /// Git branch name (if in a repo)
    pub git_branch: Option<String>,
    /// Commits ahead of upstream
    pub git_ahead: usize,
    /// Commits behind upstream
    pub git_behind: usize,
    /// Whether the Git branch / sync popover is open
    pub git_popover_open: bool,
    /// Active tab in the Git popover (`0` = Changes, `1` = Branches, `2` = History)
    pub git_popover_tab: u8,
    /// Local branches `(name, is_head)` populated when opening the popover
    pub git_branches: Vec<(String, bool)>,
    /// Changed files (staged + unstaged) populated when opening the popover
    pub git_changed_files: Vec<files_core::git_service::GitChangedFile>,
    /// Recent commits populated when opening the popover
    pub git_recent_commits: Vec<files_core::git_service::GitCommitSummary>,
    /// Commit message input state inside the Git popover Changes tab
    pub git_commit_input: crate::ui::components::text_input::TextInputState,
    /// New branch name input state inside the Git popover Branches tab
    pub git_new_branch_input: crate::ui::components::text_input::TextInputState,
    /// Whether git actions should be shown
    pub show_git_actions: bool,
    /// Current path (for display purposes)
    pub current_path: Option<String>,
    /// Set while an async folder-size walk is in flight for `folder_size_for`.
    pub folder_size_pending: bool,
    /// Path the pending/computed folder size belongs to (guards stale async results).
    pub folder_size_for: Option<crate::core::path_util::FilesPath>,
    /// Spinner animation frame (0..3) for the pending folder size.
    pub spinner_frame: u32,
    /// Monotonic request ID to discard stale async folder-size walks.
    pub folder_size_request_id: u64,
}

impl StatusBarState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Update from individual fields instead of &AppState to avoid borrow conflicts.
    pub fn sync(&mut self, item_count: usize, folder_count: usize, file_count: usize) {
        self.total_count = item_count;
        self.folder_count = folder_count;
        self.file_count = file_count;
        self.selected_count = 0;
        self.selected_size_bytes = 0;
        self.free_bytes = 0;
        self.total_bytes = 0;
        self.folder_size_pending = false;
        self.folder_size_for = None;
        self.spinner_frame = 0;
    }
}

/// Format bytes as human-readable string (KB, MB, GB, TB).
static SIZE_UNIT_MODE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Set active size unit mode (`"binary"` = 0, `"decimal"` = 1, `"bytes"` = 2).
pub fn set_size_unit_mode(mode: &str) {
    let code = match mode {
        "decimal" => 1,
        "bytes" => 2,
        _ => 0,
    };
    SIZE_UNIT_MODE.store(code, std::sync::atomic::Ordering::Relaxed);
}

pub fn format_size(bytes: u64) -> String {
    let mode = SIZE_UNIT_MODE.load(std::sync::atomic::Ordering::Relaxed);
    if mode == 2 {
        return format!("{} B", bytes);
    }
    let base: u64 = if mode == 1 { 1000 } else { 1024 };
    let kb = base;
    let mb = kb * base;
    let gb = mb * base;
    let tb = gb * base;

    if bytes >= tb {
        format!("{:.1} TB", bytes as f64 / tb as f64)
    } else if bytes >= gb {
        format!("{:.1} GB", bytes as f64 / gb as f64)
    } else if bytes >= mb {
        format!("{:.1} MB", bytes as f64 / mb as f64)
    } else if bytes >= kb {
        format!("{:.1} KB", bytes as f64 / kb as f64)
    } else {
        format!("{} B", bytes)
    }
}

/// Responsive visibility layout for the status bar based on available width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatusBarLayout {
    pub show_git_labels: bool,
    pub show_git_section: bool,
    pub show_type_counts: bool,
    pub show_sort_and_lock: bool,
    pub show_view_mode_label: bool,
    pub show_terminal_btn: bool,
    pub show_zoom_pill: bool,
    pub compact_selection_text: bool,
    pub show_selected_size: bool,
}

impl StatusBarLayout {
    pub fn for_width(width: f32) -> Self {
        Self {
            show_git_labels: width >= 820.0,
            show_git_section: width >= 700.0,
            show_type_counts: width >= 620.0,
            show_sort_and_lock: width >= 520.0,
            show_view_mode_label: width >= 480.0,
            show_terminal_btn: width >= 430.0,
            show_zoom_pill: width >= 380.0,
            compact_selection_text: width < 520.0,
            show_selected_size: width >= 400.0,
        }
    }
}

pub struct StatusBarView;

impl StatusBarView {
    fn vertical_divider() -> Div {
        div()
            .w(px(1.0))
            .h(px(18.0))
            .flex_shrink_0()
            .bg(rgba(UiConstants::DIVIDER_RGBA))
    }

    /// Fluent Git Workflow popover (Changes / Stage / Commit / Branches / History).
    pub fn build_git_popover(
        state: &StatusBarState,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        use crate::ui::components::text_input::{
            render_text_input, TextInputMode, TextInputMutator, TextInputStyle,
        };
        use std::rc::Rc;

        let v_dismiss = view.clone();
        let v_fetch = view.clone();
        let v_pull = view.clone();
        let v_push = view.clone();
        let v_stage_all = view.clone();
        let v_commit = view.clone();
        let v_create_branch = view.clone();
        let branch_label = state
            .git_branch
            .clone()
            .unwrap_or_else(|| "HEAD".to_string());
        let tab = state.git_popover_tab;
        let staged_count = state.git_changed_files.iter().filter(|f| f.staged).count();
        let total_changes = state.git_changed_files.len();
        let branches_count = state.git_branches.len();

        let commit_mutator: TextInputMutator =
            Rc::new(|this| Some(&mut this.state.status_bar.git_commit_input));
        let branch_mutator: TextInputMutator =
            Rc::new(|this| Some(&mut this.state.status_bar.git_new_branch_input));
        let input_style = TextInputStyle::dialog();

        let mut panel = div()
            .id("git-popover-panel")
            .absolute()
            .bottom(px(38.0))
            .right(px(12.0))
            .w(px(360.0))
            .p(px(10.0))
            .rounded(px(8.0))
            .bg(rgba(UiConstants::BG_FLYOUT_MICA_RGBA))
            .border_1()
            .border_color(rgba(UiConstants::SURFACE_STROKE_FLYOUT_RGBA))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            })
            // Header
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
                            .gap(px(6.0))
                            .child(
                                div()
                                    .font_family(UiConstants::FONT_ICONS)
                                    .text_size(px(13.0))
                                    .text_color(rgb(UiConstants::ACCENT_COLOR_RGB))
                                    .child("\u{E8AD}"),
                            )
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight(600.0))
                                    .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                                    .child(branch_label),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                            .child(format!("{} ↑  {} ↓", state.git_ahead, state.git_behind)),
                    ),
            )
            // Fetch / Pull / Push bar
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(4.0))
                    .children(
                        [
                            ("Fetch", "fetch", v_fetch),
                            ("Pull", "pull", v_pull),
                            ("Push", "push", v_push),
                        ]
                        .into_iter()
                        .map(|(label, op, v_btn)| {
                            div()
                                .id(format!("git-op-{op}"))
                                .flex_1()
                                .py(px(5.0))
                                .rounded(px(4.0))
                                .bg(rgba(0xFFFFFF12u32))
                                .hover(|s| s.bg(rgba(0xFFFFFF20u32)))
                                .cursor_pointer()
                                .flex()
                                .justify_center()
                                .text_size(px(12.0))
                                .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    cx.stop_propagation();
                                    v_btn.update(cx, |this, cx| {
                                        this.run_git_sync_action(op, cx);
                                    });
                                })
                                .child(label)
                        }),
                    ),
            )
            // Tabs: Changes | Branches | History
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(4.0))
                    .children(
                        [
                            (0u8, format!("Changes ({total_changes})")),
                            (1u8, format!("Branches ({branches_count})")),
                            (2u8, "History".to_string()),
                        ]
                        .into_iter()
                        .map(|(idx, label)| {
                            let v_tab = view.clone();
                            let active = tab == idx;
                            div()
                                .id(format!("git-tab-{idx}"))
                                .flex_1()
                                .py(px(4.0))
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .flex()
                                .justify_center()
                                .text_size(px(11.5))
                                .bg(if active {
                                    rgba(UiConstants::ACCENT_RGBA)
                                } else {
                                    rgba(0xFFFFFF0Cu32)
                                })
                                .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    cx.stop_propagation();
                                    v_tab.update(cx, |this, cx| {
                                        this.set_git_popover_tab(idx, cx);
                                    });
                                })
                                .child(label)
                        }),
                    ),
            )
            .child(div().h(px(1.0)).bg(rgba(UiConstants::DIVIDER_RGBA)));

        panel = match tab {
            0 => {
                // Changes tab: commit box + Stage All / Commit + changed file rows
                let can_commit = staged_count > 0 && !state.git_commit_input.text.trim().is_empty();
                panel
                    .child(render_text_input(
                        "git-commit-msg",
                        &state.git_commit_input,
                        "Commit message...",
                        true,
                        false,
                        TextInputMode::SingleLine,
                        input_style,
                        view.clone(),
                        commit_mutator,
                        None,
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .id("git-stage-all")
                                    .px(px(10.0))
                                    .py(px(5.0))
                                    .rounded(px(4.0))
                                    .bg(rgba(0xFFFFFF12u32))
                                    .hover(|s| s.bg(rgba(0xFFFFFF20u32)))
                                    .cursor_pointer()
                                    .text_size(px(12.0))
                                    .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        cx.stop_propagation();
                                        v_stage_all.update(cx, |this, cx| {
                                            this.git_stage_all(cx);
                                        });
                                    })
                                    .child("Stage All"),
                            )
                            .child(
                                div()
                                    .id("git-commit-btn")
                                    .flex_1()
                                    .py(px(5.0))
                                    .rounded(px(4.0))
                                    .flex()
                                    .justify_center()
                                    .cursor_pointer()
                                    .bg(if can_commit {
                                        rgba(UiConstants::ACCENT_RGBA)
                                    } else {
                                        rgba(0xFFFFFF10u32)
                                    })
                                    .text_size(px(12.0))
                                    .text_color(if can_commit {
                                        rgb(0xFFFFFF)
                                    } else {
                                        rgb(UiConstants::TEXT_MUTED_RGB)
                                    })
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        cx.stop_propagation();
                                        if can_commit {
                                            v_commit.update(cx, |this, cx| {
                                                this.git_commit_staged(cx);
                                            });
                                        }
                                    })
                                    .child(format!("Commit ({staged_count})")),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .max_h(px(210.0))
                            .overflow_hidden()
                            .when(state.git_changed_files.is_empty(), |el| {
                                el.child(
                                    div()
                                        .py(px(10.0))
                                        .text_size(px(12.0))
                                        .text_color(rgb(UiConstants::TEXT_MUTED_RGB))
                                        .child("Working tree clean"),
                                )
                            })
                            .children(state.git_changed_files.iter().enumerate().map(
                                |(idx, cf)| {
                                    let v_act = view.clone();
                                    let rel = cf.path.clone();
                                    let is_staged = cf.staged;
                                    let badge = if is_staged { "S" } else { "U" };
                                    div()
                                        .id(("git-changed", idx))
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(6.0))
                                        .px(px(6.0))
                                        .py(px(3.0))
                                        .rounded(px(4.0))
                                        .hover(|s| s.bg(rgba(UiConstants::BG_ITEM_HOVER_RGBA)))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .gap(px(6.0))
                                                .flex_1()
                                                .min_w(px(0.0))
                                                .child(
                                                    div()
                                                        .text_size(px(10.5))
                                                        .font_weight(FontWeight(600.0))
                                                        .text_color(if is_staged {
                                                            rgb(0x6CCB5F)
                                                        } else {
                                                            rgb(0xF5B942)
                                                        })
                                                        .child(badge),
                                                )
                                                .child(
                                                    div()
                                                        .truncate()
                                                        .text_size(px(11.5))
                                                        .text_color(rgb(
                                                            UiConstants::TEXT_PRIMARY_RGB,
                                                        ))
                                                        .child(cf.path.clone()),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .id(("git-stage-toggle", idx))
                                                .px(px(6.0))
                                                .py(px(2.0))
                                                .rounded(px(3.0))
                                                .bg(rgba(0xFFFFFF12u32))
                                                .hover(|s| s.bg(rgba(0xFFFFFF25u32)))
                                                .cursor_pointer()
                                                .text_size(px(11.0))
                                                .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                                    cx.stop_propagation();
                                                    let p = rel.clone();
                                                    v_act.update(cx, |this, cx| {
                                                        if is_staged {
                                                            this.git_unstage_file(p, cx);
                                                        } else {
                                                            this.git_stage_file(p, cx);
                                                        }
                                                    });
                                                })
                                                .child(if is_staged { "−" } else { "+" }),
                                        )
                                },
                            )),
                    )
            }
            1 => {
                // Branches tab: create branch input + clickable local branches
                panel
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(6.0))
                            .child(
                                div().flex_1().child(render_text_input(
                                    "git-new-branch",
                                    &state.git_new_branch_input,
                                    "New branch name...",
                                    true,
                                    false,
                                    TextInputMode::SingleLine,
                                    input_style,
                                    view.clone(),
                                    branch_mutator,
                                    None,
                                )),
                            )
                            .child(
                                div()
                                    .id("git-create-branch-btn")
                                    .px(px(10.0))
                                    .flex()
                                    .items_center()
                                    .rounded(px(4.0))
                                    .bg(rgba(UiConstants::ACCENT_RGBA))
                                    .cursor_pointer()
                                    .text_size(px(12.0))
                                    .text_color(rgb(0xFFFFFF))
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        cx.stop_propagation();
                                        v_create_branch.update(cx, |this, cx| {
                                            this.git_create_branch(cx);
                                        });
                                    })
                                    .child("+ Create"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .max_h(px(210.0))
                            .overflow_hidden()
                            .children(state.git_branches.iter().map(|(name, is_head)| {
                                let v_b = view.clone();
                                let b_name = name.clone();
                                let active = *is_head;
                                div()
                                    .id(format!("git-branch-{name}"))
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .px(px(8.0))
                                    .py(px(5.0))
                                    .rounded(px(4.0))
                                    .cursor_pointer()
                                    .when(active, |el| {
                                        el.bg(rgba(UiConstants::BG_ITEM_SELECTED_RGBA))
                                    })
                                    .hover(|s| s.bg(rgba(UiConstants::BG_ITEM_HOVER_RGBA)))
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        cx.stop_propagation();
                                        if !active {
                                            v_b.update(cx, |this, cx| {
                                                this.checkout_git_branch(b_name.clone(), cx);
                                            });
                                        }
                                    })
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                                            .child(name.clone()),
                                    )
                                    .when(active, |el| {
                                        el.child(
                                            div()
                                                .font_family(UiConstants::FONT_ICONS)
                                                .text_size(px(11.0))
                                                .text_color(rgb(UiConstants::ACCENT_COLOR_RGB))
                                                .child("\u{E73E}"),
                                        )
                                    })
                            })),
                    )
            }
            _ => {
                // History tab: recent commits
                panel.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .max_h(px(240.0))
                        .overflow_hidden()
                        .when(state.git_recent_commits.is_empty(), |el| {
                            el.child(
                                div()
                                    .py(px(10.0))
                                    .text_size(px(12.0))
                                    .text_color(rgb(UiConstants::TEXT_MUTED_RGB))
                                    .child("No commits yet"),
                            )
                        })
                        .children(state.git_recent_commits.iter().map(|c| {
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .px(px(6.0))
                                .py(px(4.0))
                                .rounded(px(4.0))
                                .bg(rgba(0xFFFFFF06u32))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .px(px(5.0))
                                                .py(px(1.0))
                                                .rounded(px(3.0))
                                                .bg(rgba(0x0078D433u32))
                                                .text_size(px(10.5))
                                                .text_color(rgb(UiConstants::ACCENT_COLOR_RGB))
                                                .child(c.short_oid.clone()),
                                        )
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(px(11.5))
                                                .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                                                .child(c.summary.clone()),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.5))
                                        .text_color(rgb(UiConstants::TEXT_MUTED_RGB))
                                        .child(c.author.clone()),
                                )
                        })),
                )
            }
        };

        div()
            .id("git-popover-backdrop")
            .absolute()
            .inset_0()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                v_dismiss.update(cx, |this, cx| this.close_git_branch_popover(cx));
            })
            .child(panel)
    }

    pub fn build(
        state: &StatusBarState,
        app: &AppState,
        loc: &crate::localization::localization::LocalizationManager,
        view: Entity<crate::app::AppWindow>,
        available_width: f32,
    ) -> impl IntoElement {
        use crate::config::config::ViewMode;
        use crate::storage::storage::FileType;

        let layout = StatusBarLayout::for_width(available_width);
        let active_pane = app.active_pane_focus();
        let pv = app.pane_view(active_pane);
        let zoom_level = pv.zoom_level.clamp(0.0, 1.0);
        let zoom_pct = (zoom_level * 100.0).round() as u32;

        let (view_icon, view_label) = match pv.view_mode {
            ViewMode::Details => ("\u{E8FD}", "Details"),
            ViewMode::List => ("\u{EA37}", "List"),
            ViewMode::Columns => ("\u{E8F1}", "Columns"),
            ViewMode::Cards => ("\u{E8A9}", "Cards"),
            ViewMode::Grid => ("\u{E80A}", "Icons"),
            ViewMode::Tree => ("\u{F0E2}", "Tree"),
        };

        let is_zoom_menu_open = matches!(
            app.active_dialog,
            Some(crate::ui::components::dialogs::DialogType::ZoomSlider { .. })
        );

        let mut selected_folders = 0usize;
        if state.selected_count > 0 {
            for &idx in &pv.selected_indices {
                if let Some(item) = pv.items.get(idx)
                    && matches!(item.file_type, FileType::Directory) {
                        selected_folders += 1;
                    }
            }
        }
        let selected_files = state.selected_count.saturating_sub(selected_folders);

        let folder_count_label = if state.selected_count > 0 {
            format!("{}/{}", selected_folders, state.folder_count)
        } else {
            format!("{}", state.folder_count)
        };
        let file_count_label = if state.selected_count > 0 {
            format!("{}/{}", selected_files, state.file_count)
        } else {
            format!("{}", state.file_count)
        };

        let (sort_prio_icon, sort_prio_badge, sort_prio_tooltip, sort_prio_active_accent) =
            if pv.sort.folders_first {
                (
                    "\u{E8B7}",
                    Some("\u{E74A}"),
                    "Sort: Folders first (click for Files first)",
                    false,
                )
            } else if pv.sort.files_first {
                (
                    "\u{E7C3}",
                    Some("\u{E74A}"),
                    "Sort: Files first (click for Interleaved)",
                    true,
                )
            } else {
                (
                    "\u{E8CB}",
                    None,
                    "Sort: Interleaved folders & files (click for Folders first)",
                    true,
                )
            };

        let item_count_text = if state.total_count == 1 {
            "1 item".to_string()
        } else {
            let cnt = state.total_count.to_string();
            let s = loc.t_ref_with_args("status_items", &[("count", cnt.as_str())]);
            if s == "status_items" {
                format!("{} items", state.total_count)
            } else {
                s
            }
        };

        let selected_count_text = if state.selected_count > 0 {
            let cnt = state.selected_count.to_string();
            if layout.compact_selection_text {
                let s = loc.t_ref_with_args("status_selected", &[("count", cnt.as_str())]);
                Some(if s == "status_selected" {
                    format!("{} selected", state.selected_count)
                } else {
                    s
                })
            } else if state.selected_count == 1 {
                Some("1 item selected".to_string())
            } else {
                let s = loc.t_ref_with_args("status_selected", &[("count", cnt.as_str())]);
                Some(if s == "status_selected" {
                    format!("{} items selected", state.selected_count)
                } else {
                    s
                })
            }
        } else {
            None
        };

        let sel_size_label = if !layout.show_selected_size {
            None
        } else if state.selected_size_bytes > 0 {
            Some(format_size(state.selected_size_bytes))
        } else if state.folder_size_pending {
            let dots = ".".repeat((state.spinner_frame % 4) as usize);
            Some(format!("Calculating{}", dots))
        } else {
            None
        };

        // ── LEFT STACK (`StatusBar.xaml` Left Column: Spacing="8", TextFillColorSecondaryBrush)
        let mut left_row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .flex_1()
            .min_w(px(0.0))
            .overflow_hidden()
            .child(
                div()
                    .flex_shrink_0()
                    .whitespace_nowrap()
                    .text_size(px(12.0))
                    .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                    .child(item_count_text),
            );

        if let Some(sel_text) = selected_count_text {
            left_row = left_row
                .child(Self::vertical_divider())
                .child(
                    div()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(12.0))
                        .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                        .child(sel_text),
                );
        }

        if let Some(size_text) = sel_size_label {
            left_row = left_row
                .child(Self::vertical_divider())
                .child(
                    div()
                        .flex_shrink_0()
                        .whitespace_nowrap()
                        .text_size(px(12.0))
                        .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                        .child(size_text),
                );
        }

        // ── RIGHT STACK (Fluent WinUI 3 + File Pilot status bar controls)
        let mut right_row = div()
            .flex()
            .flex_row()
            .items_center()
            .flex_shrink_0()
            .gap(px(4.0));

        let mut right_has_preceding = false;

        if layout.show_git_section
            && state.show_git_actions
            && let Some(branch) = state.git_branch.as_ref()
        {
            if layout.show_git_labels {
                let v_git_sync = view.clone();
                right_row = right_row
                    .child(
                        div()
                            .id("status-git-sync")
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .px(px(6.0))
                            .py(px(3.0))
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgba(UiConstants::BG_ITEM_HOVER_RGBA)))
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                cx.stop_propagation();
                                v_git_sync.update(cx, |this, cx| {
                                    this.run_git_sync_action("fetch", cx);
                                });
                            })
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_family(UiConstants::FONT_ICONS)
                                    .text_color(rgb(UiConstants::ACCENT_COLOR_RGB))
                                    .child("\u{E895}"),
                            )
                            .child(
                                div()
                                    .whitespace_nowrap()
                                    .text_size(px(12.0))
                                    .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                                    .child(format!("{} ↑  {} ↓", state.git_ahead, state.git_behind)),
                            ),
                    )
                    .child(Self::vertical_divider());
            }

            let v_git_branch = view.clone();
            right_row = right_row.child(
                div()
                    .id("status-git-branch")
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .px(px(6.0))
                    .py(px(3.0))
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .when(state.git_popover_open, |el| {
                        el.bg(rgba(UiConstants::BG_ITEM_SELECTED_RGBA))
                    })
                    .hover(|s| s.bg(rgba(UiConstants::BG_ITEM_HOVER_RGBA)))
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        cx.stop_propagation();
                        v_git_branch.update(cx, |this, cx| {
                            this.toggle_git_branch_popover(cx);
                        });
                    })
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_family(UiConstants::FONT_ICONS)
                            .text_color(rgb(UiConstants::ACCENT_COLOR_RGB))
                            .child("\u{E8AD}"),
                    )
                    .child(
                        div()
                            .max_w(px(110.0))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(12.0))
                            .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                            .child(branch.clone()),
                    ),
            );
            right_has_preceding = true;
        }

        // Open in Terminal button (`\u{E756}`)
        if layout.show_terminal_btn {
            if right_has_preceding {
                right_row = right_row.child(Self::vertical_divider());
            }
            let v_term = view.clone();
            let v_term_hover = view.clone();
            right_row = right_row.child(
                div()
                    .id("status-open-terminal")
                    .flex()
                    .items_center()
                    .justify_center()
                    .px(px(6.0))
                    .py(px(4.0))
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                    .hover(|s| {
                        s.bg(rgba(UiConstants::BG_ITEM_HOVER_RGBA))
                            .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                    })
                    .on_hover(move |hovered, win, cx| {
                        let h = *hovered;
                        let pos = win.mouse_position();
                        let v = v_term_hover.clone();
                        v.update(cx, |this, cx| {
                            if h {
                                this.start_button_tooltip(
                                    "Open in Terminal".to_string(),
                                    None,
                                    pos,
                                    cx,
                                );
                            } else {
                                this.stop_button_tooltip(cx);
                            }
                        });
                    })
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        v_term.update(cx, |this, cx| {
                            this.stop_button_tooltip(cx);
                            this.dispatch_action(
                                crate::core::action_registry::ActionKind::OpenTerminal,
                                cx,
                            );
                        });
                    })
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_family(UiConstants::FONT_ICONS)
                            .child("\u{E756}"),
                    ),
            );
            right_has_preceding = true;
        }

        // 1. Folders count indicator (`\u{E8B7}` + count) & 2. Files count indicator (`\u{E7C3}` + count)
        if layout.show_type_counts {
            if right_has_preceding {
                right_row = right_row.child(Self::vertical_divider());
            }
            let v_folders_hover = view.clone();
            let folder_tip = if state.selected_count > 0 {
                format!(
                    "{} of {} folders selected",
                    selected_folders, state.folder_count
                )
            } else {
                format!("{} folders", state.folder_count)
            };
            right_row = right_row.child(
                div()
                    .id("status-folders-count")
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(5.0))
                    .px(px(6.0))
                    .py(px(3.0))
                    .rounded(px(4.0))
                    .hover(|s| s.bg(rgba(UiConstants::BG_ITEM_HOVER_RGBA)))
                    .on_hover(move |hovered, win, cx| {
                        let h = *hovered;
                        let tip = folder_tip.clone();
                        let pos = win.mouse_position();
                        let v = v_folders_hover.clone();
                        v.update(cx, |this, cx| {
                            if h {
                                this.start_button_tooltip(tip, None, pos, cx);
                            } else {
                                this.stop_button_tooltip(cx);
                            }
                        });
                    })
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_family(UiConstants::FONT_ICONS)
                            .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                            .child("\u{E8B7}"),
                    )
                    .child(
                        div()
                            .whitespace_nowrap()
                            .text_size(px(12.0))
                            .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                            .child(folder_count_label),
                    ),
            );

            let v_files_hover = view.clone();
            let file_tip = if state.selected_count > 0 {
                format!("{} of {} files selected", selected_files, state.file_count)
            } else {
                format!("{} files", state.file_count)
            };
            right_row = right_row.child(
                div()
                    .id("status-files-count")
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(5.0))
                    .px(px(6.0))
                    .py(px(3.0))
                    .rounded(px(4.0))
                    .hover(|s| s.bg(rgba(UiConstants::BG_ITEM_HOVER_RGBA)))
                    .on_hover(move |hovered, win, cx| {
                        let h = *hovered;
                        let tip = file_tip.clone();
                        let pos = win.mouse_position();
                        let v = v_files_hover.clone();
                        v.update(cx, |this, cx| {
                            if h {
                                this.start_button_tooltip(tip, None, pos, cx);
                            } else {
                                this.stop_button_tooltip(cx);
                            }
                        });
                    })
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_family(UiConstants::FONT_ICONS)
                            .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                            .child("\u{E7C3}"),
                    )
                    .child(
                        div()
                            .whitespace_nowrap()
                            .text_size(px(12.0))
                            .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                            .child(file_count_label),
                    ),
            );
            right_has_preceding = true;
        }

        // 3. 3-state Folder/File Sort Placement Toggle (Folders first -> Files first -> Interleaved)
        if layout.show_sort_and_lock {
            let v_sort_click = view.clone();
            let v_sort_hover = view.clone();
            let tip_str = sort_prio_tooltip.to_string();
            right_row = right_row.child(
                div()
                    .id("status-sort-priority-toggle")
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .gap(px(2.0))
                    .px(px(6.0))
                    .py(px(4.0))
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .bg(if sort_prio_active_accent {
                        rgba(0x0078D422u32)
                    } else {
                        rgba(0x00000000u32)
                    })
                    .hover(|s| s.bg(rgba(UiConstants::BG_ITEM_HOVER_RGBA)))
                    .on_hover(move |hovered, win, cx| {
                        let h = *hovered;
                        let tip = tip_str.clone();
                        let pos = win.mouse_position();
                        let v = v_sort_hover.clone();
                        v.update(cx, |this, cx| {
                            if h {
                                this.start_button_tooltip(tip, None, pos, cx);
                            } else {
                                this.stop_button_tooltip(cx);
                            }
                        });
                    })
                    .on_mouse_down(MouseButton::Left, move |event, _win, cx| {
                        let pos = event.position;
                        v_sort_click.update(cx, |this, cx| {
                            this.cycle_sort_priority(cx);
                            let av = this.state.active_view();
                            let new_tip = if av.sort.folders_first {
                                "Sort: Folders first (click for Files first)"
                            } else if av.sort.files_first {
                                "Sort: Files first (click for Interleaved)"
                            } else {
                                "Sort: Interleaved folders & files (click for Folders first)"
                            };
                            this.button_tooltip = Some(crate::app_state::ButtonTooltipData {
                                text: new_tip.to_string(),
                                shortcut: None,
                                position: pos,
                            });
                            cx.notify();
                        });
                    })
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_family(UiConstants::FONT_ICONS)
                            .text_color(if sort_prio_active_accent {
                                rgb(0x60CDFF)
                            } else {
                                rgba(UiConstants::TEXT_SECONDARY_RGBA)
                            })
                            .child(sort_prio_icon),
                    )
                    .children(sort_prio_badge.map(|badge| {
                        div()
                            .text_size(px(8.5))
                            .font_family(UiConstants::FONT_ICONS)
                            .text_color(rgb(0x60CDFF))
                            .child(badge)
                    })),
            );
            right_has_preceding = true;
        }

        // 4. View Mode Switcher, Lock Folder Option & Scrollable Zoom Controls (File Pilot + WinUI 3 Fluent style)
        {
            let is_locked = pv.view_lock_enabled;
            let v_lock = view.clone();
            let v_lock_hover = view.clone();
            let v_mode_click = view.clone();
            let v_mode_hover = view.clone();
            let v_mode_wheel = view.clone();
            let v_pct_click = view.clone();
            let v_pct_hover = view.clone();
            let v_pct_wheel = view;

            let zoom_clamped = zoom_level.clamp(0.0, 1.0);
            let btn_w = 56.0;
            let fill_w = (btn_w * zoom_clamped).round();

            if right_has_preceding {
                right_row = right_row.child(Self::vertical_divider());
            }

            if layout.show_sort_and_lock {
                right_row = right_row.child(
                    div()
                        .id("status-lock-folder-view")
                        .flex()
                        .items_center()
                        .justify_center()
                        .px(px(6.0))
                        .py(px(4.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .bg(if is_locked {
                            rgba(0x0078D422u32)
                        } else {
                            rgba(0x00000000u32)
                        })
                        .hover(|s| s.bg(rgba(UiConstants::BG_ITEM_HOVER_RGBA)))
                        .on_hover(move |hovered, win, cx| {
                            let h = *hovered;
                            let pos = win.mouse_position();
                            let v = v_lock_hover.clone();
                            v.update(cx, |this, cx| {
                                if h {
                                    let tip = if is_locked {
                                        "View locked for this folder (click to unlock)".to_string()
                                    } else {
                                        "Lock view and zoom for this folder".to_string()
                                    };
                                    this.start_button_tooltip(tip, None, pos, cx);
                                } else {
                                    this.stop_button_tooltip(cx);
                                }
                            });
                        })
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            v_lock.update(cx, |this, cx| {
                                this.toggle_view_lock(cx);
                            });
                        })
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_family(UiConstants::FONT_ICONS)
                                .text_color(if is_locked {
                                    rgb(0x60CDFF)
                                } else {
                                    rgba(UiConstants::TEXT_SECONDARY_RGBA)
                                })
                                .child(if is_locked { "\u{E72E}" } else { "\u{E785}" }),
                        ),
                );
            }

            let mut view_mode_btn = div()
                .id("status-view-mode")
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .px(px(7.0))
                .py(px(3.0))
                .rounded(px(4.0))
                .cursor_pointer()
                .bg(if is_zoom_menu_open {
                    rgba(UiConstants::BG_ITEM_HOVER_RGBA)
                } else {
                    rgba(0x00000000u32)
                })
                .hover(|s| s.bg(rgba(UiConstants::BG_ITEM_HOVER_RGBA)))
                .on_hover(move |hovered, win, cx| {
                    let h = *hovered;
                    let pos = win.mouse_position();
                    let v = v_mode_hover.clone();
                    v.update(cx, |this, cx| {
                        if h {
                            this.start_button_tooltip(
                                "View layout (scroll on hover to zoom)".to_string(),
                                None,
                                pos,
                                cx,
                            );
                        } else {
                            this.stop_button_tooltip(cx);
                        }
                    });
                })
                .on_scroll(move |event, _win, cx| {
                    cx.stop_propagation();
                    let delta = event.delta.pixel_delta(px(22.0));
                    let delta_y: f32 = delta.y.into();
                    if delta_y.abs() < 0.25 {
                        return;
                    }
                    let step = if delta_y > 0.0 { 0.05 } else { -0.05 };
                    v_mode_wheel.update(cx, |this, cx| {
                        let next = (this.state.active_view().zoom_level + step).clamp(0.0, 1.0);
                        this.set_zoom_level(next, cx);
                    });
                })
                .on_mouse_down(MouseButton::Left, move |event, _win, cx| {
                    v_mode_click.update(cx, |this, cx| {
                        this.stop_button_tooltip(cx);
                        let mut pos = event.position;
                        pos.y -= px(320.0);
                        pos.x -= px(260.0);
                        this.open_zoom_slider(pos, cx);
                    });
                })
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_family(UiConstants::FONT_ICONS)
                        .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                        .child(view_icon),
                );

            if layout.show_view_mode_label {
                view_mode_btn = view_mode_btn.child(
                    div()
                        .whitespace_nowrap()
                        .text_size(px(12.0))
                        .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                        .child(view_label),
                );
            }

            right_row = right_row.child(view_mode_btn);

            if layout.show_zoom_pill {
                right_row = right_row.child(
                    div()
                        .id("status-zoom-controls")
                        .relative()
                        .w(px(btn_w))
                        .h(px(22.0))
                        .rounded(px(4.0))
                        .overflow_hidden()
                        .border(px(1.0))
                        .border_color(rgba(UiConstants::SURFACE_STROKE_FLYOUT_RGBA))
                        .bg(rgba(0xFFFFFF0Cu32))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgba(UiConstants::BG_ITEM_HOVER_RGBA)))
                        .on_hover(move |hovered, win, cx| {
                            let h = *hovered;
                            let pos = win.mouse_position();
                            let v = v_pct_hover.clone();
                            v.update(cx, |this, cx| {
                                if h {
                                    this.start_button_tooltip(
                                        "Zoom level (scroll to adjust, double-click to reset)"
                                            .to_string(),
                                        None,
                                        pos,
                                        cx,
                                    );
                                } else {
                                    this.stop_button_tooltip(cx);
                                }
                            });
                        })
                        .on_scroll(move |event, _win, cx| {
                            cx.stop_propagation();
                            let delta = event.delta.pixel_delta(px(22.0));
                            let delta_y: f32 = delta.y.into();
                            if delta_y.abs() < 0.25 {
                                return;
                            }
                            let step = if delta_y > 0.0 { 0.05 } else { -0.05 };
                            v_pct_wheel.update(cx, |this, cx| {
                                let next =
                                    (this.state.active_view().zoom_level + step).clamp(0.0, 1.0);
                                this.set_zoom_level(next, cx);
                            });
                        })
                        .on_mouse_down(MouseButton::Left, move |event, _win, cx| {
                            v_pct_click.update(cx, |this, cx| {
                                this.stop_button_tooltip(cx);
                                if event.click_count == 2 {
                                    this.reset_zoom(cx);
                                } else {
                                    let mut pos = event.position;
                                    pos.y -= px(320.0);
                                    pos.x -= px(260.0);
                                    this.open_zoom_slider(pos, cx);
                                }
                            });
                        })
                        .child(
                            // Progress bar filling from left to right signifying the percentage
                            div()
                                .absolute()
                                .top_0()
                                .bottom_0()
                                .left_0()
                                .w(px(fill_w))
                                .bg(rgba(0x0078D433u32)),
                        )
                        .child(
                            // Solid accent active underline indicator filling from left to right
                            div()
                                .absolute()
                                .bottom_0()
                                .left_0()
                                .h(px(2.0))
                                .w(px(fill_w))
                                .bg(rgb(0x0078D4)),
                        )
                        .child(
                            // Centered percentage label
                            div()
                                .relative()
                                .size_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(11.5))
                                .font_weight(FontWeight(500.0))
                                .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                                .child(format!("{}%", zoom_pct)),
                        ),
                );
            }
        }

        div()
            .id("status-bar")
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .overflow_hidden()
            .h(px(UiConstants::STATUS_BAR_HEIGHT_RAW as f32))
            .w_full()
            .px(px(12.0))
            .bg(rgba(UiConstants::BG_STATUS_BAR_RGBA))
            .border_t(px(1.0))
            .border_color(rgba(UiConstants::DIVIDER_RGBA))
            .child(left_row)
            .child(right_row)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn test_status_bar_format_size() {
        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(2048), "2.0 KB");
        assert_eq!(format_size(5 * 1024 * 1024), "5.0 MB");
    }

    #[test]
    fn test_status_bar_state_sync() {
        let mut st = StatusBarState::new();
        st.selected_count = 5;
        st.sync(120, 20, 100);
        assert_eq!(st.total_count, 120);
        assert_eq!(st.folder_count, 20);
        assert_eq!(st.file_count, 100);
        assert_eq!(st.selected_count, 0);
    }

    #[test]
    fn test_status_bar_layout_progressive_breakpoints() {
        let wide = StatusBarLayout::for_width(1000.0);
        assert!(wide.show_git_labels);
        assert!(wide.show_git_section);
        assert!(wide.show_type_counts);
        assert!(wide.show_sort_and_lock);
        assert!(wide.show_view_mode_label);
        assert!(wide.show_terminal_btn);
        assert!(wide.show_zoom_pill);
        assert!(!wide.compact_selection_text);
        assert!(wide.show_selected_size);

        let med = StatusBarLayout::for_width(650.0);
        assert!(!med.show_git_section);
        assert!(med.show_type_counts);
        assert!(med.show_sort_and_lock);
        assert!(med.show_zoom_pill);

        let narrow = StatusBarLayout::for_width(490.0);
        assert!(!narrow.show_type_counts);
        assert!(!narrow.show_sort_and_lock);
        assert!(narrow.show_view_mode_label);
        assert!(narrow.show_terminal_btn);
        assert!(narrow.show_zoom_pill);
        assert!(narrow.compact_selection_text);

        let ultra = StatusBarLayout::for_width(340.0);
        assert!(!ultra.show_view_mode_label);
        assert!(!ultra.show_terminal_btn);
        assert!(!ultra.show_zoom_pill);
        assert!(!ultra.show_selected_size);
    }
}
