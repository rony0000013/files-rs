//! `AppWindow` actions for Disk Usage Analyzer (WizTree treemap) and Filee-style local file tools.

use crate::app_state::AppWindow;
use crate::core::file_tools::FileToolAction;
use crate::ui::components::dialogs::disk_usage_dialog::DiskUsageDialogState;
use crate::ui::components::dialogs::file_tools_dialog::FileToolsDialogState;
use crate::ui::components::dialogs::DialogType;
use crate::ui::components::radial_dial::RadialDialState;
use crate::ui::components::status_center::ToastSeverity;
use gpui::*;
use std::path::PathBuf;

impl AppWindow {
    /// Open or drill into the WizTree-style 2D Squarified Treemap dialog for `path`.
    pub fn open_disk_usage_analyzer(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let (history, next_req_id) = match &self.state.active_dialog {
            Some(DialogType::DiskUsage { state }) => {
                let mut h = state.history.clone();
                if state.root_path != path {
                    h.push(state.root_path.clone());
                }
                (h, state.request_id.wrapping_add(1))
            }
            _ => (Vec::new(), 1u64),
        };

        let mut new_state = DiskUsageDialogState::new(path.clone(), next_req_id);
        new_state.history = history;
        new_state.win_w = f32::from(self.state.last_window_size.width).max(960.0);
        new_state.win_h = f32::from(self.state.last_window_size.height).max(640.0);
        self.state.active_dialog = Some(DialogType::DiskUsage {
            state: Box::new(new_state),
        });
        cx.notify();

        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            crate::core::disk_usage::collect_directory_usage(&path)
        });
        cx.foreground_executor()
            .spawn(async move {
                let nodes = bg.await;
                let total_bytes: u64 = nodes.iter().map(|n| n.size).sum();
                let _ = weak.update(&mut async_cx, |this, cx| {
                    if let Some(DialogType::DiskUsage { ref mut state }) = this.state.active_dialog
                        && state.request_id == next_req_id
                    {
                        state.nodes = nodes;
                        state.total_bytes = total_bytes;
                        state.loading = false;
                        cx.notify();
                    }
                });
            })
            .detach();
    }

    pub fn disk_usage_drill_up(&mut self, cx: &mut Context<Self>) {
        let parent = match &self.state.active_dialog {
            Some(DialogType::DiskUsage { state }) => state.root_path.parent().map(|p| p.to_path_buf()),
            _ => None,
        };
        if let Some(p) = parent {
            self.open_disk_usage_analyzer(p, cx);
        }
    }

    pub fn disk_usage_navigate_back(&mut self, cx: &mut Context<Self>) {
        let prev = match &mut self.state.active_dialog {
            Some(DialogType::DiskUsage { state }) => state.history.pop(),
            _ => None,
        };
        if let Some(p) = prev {
            // Re-run scan for popped path without pushing back onto history.
            let next_req_id = match &mut self.state.active_dialog {
                Some(DialogType::DiskUsage { state }) => {
                    state.root_path = p.clone();
                    state.loading = true;
                    state.hovered_index = None;
                    state.selected_index = None;
                    state.request_id = state.request_id.wrapping_add(1);
                    state.request_id
                }
                _ => return,
            };
            cx.notify();
            let weak = cx.weak_entity();
            let mut async_cx = cx.to_async();
            let bg = cx.background_executor().spawn(async move {
                crate::core::disk_usage::collect_directory_usage(&p)
            });
            cx.foreground_executor()
                .spawn(async move {
                    let nodes = bg.await;
                    let total_bytes: u64 = nodes.iter().map(|n| n.size).sum();
                    let _ = weak.update(&mut async_cx, |this, cx| {
                        if let Some(DialogType::DiskUsage { ref mut state }) = this.state.active_dialog
                            && state.request_id == next_req_id
                        {
                            state.nodes = nodes;
                            state.total_bytes = total_bytes;
                            state.loading = false;
                            cx.notify();
                        }
                    });
                })
                .detach();
        }
    }

    pub fn disk_usage_select_index(&mut self, idx: usize, cx: &mut Context<Self>) {
        if let Some(DialogType::DiskUsage { ref mut state }) = self.state.active_dialog {
            state.selected_index = Some(idx);
            cx.notify();
        }
    }

    pub fn disk_usage_set_view_mode(
        &mut self,
        mode: crate::ui::components::dialogs::disk_usage_dialog::DiskUsageViewMode,
        cx: &mut Context<Self>,
    ) {
        if let Some(DialogType::DiskUsage { ref mut state }) = self.state.active_dialog {
            state.view_mode = mode;
            cx.notify();
        }
    }

    pub fn disk_usage_trash_item(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let root_to_refresh = match &self.state.active_dialog {
            Some(DialogType::DiskUsage { state }) => state.root_path.clone(),
            _ => return,
        };
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move { trash::delete(&path) });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    match res {
                        Ok(()) => {
                            this.push_toast("Moved item to Recycle Bin / Trash.", ToastSeverity::Info, cx);
                            this.open_disk_usage_analyzer(root_to_refresh, cx);
                            this.refresh(cx);
                        }
                        Err(e) => {
                            this.push_toast(format!("Failed to trash item: {e}"), ToastSeverity::Error, cx);
                        }
                    }
                });
            })
            .detach();
    }

    /// Open the Filee-style cursor-centered 2-level Radial "Donut" Dial for `paths`.
    pub fn open_radial_dial(&mut self, center: Point<Pixels>, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let nodes = crate::core::file_tools::radial_menu_for_paths(&paths);
        if nodes.is_empty() {
            self.push_toast(
                "No local convert/tool actions available for the selected item(s).",
                ToastSeverity::Info,
                cx,
            );
            return;
        }
        self.state.active_dialog = None;
        self.state.radial_dial = Some(RadialDialState::new(center, paths, nodes));
        cx.notify();
    }

    pub fn radial_dial_enter_submenu(
        &mut self,
        title: String,
        children: Vec<crate::core::file_tools::ToolMenuEntry>,
        cx: &mut Context<Self>,
    ) {
        if let Some(ref mut dial) = self.state.radial_dial {
            dial.active_submenu = Some((title, children));
            dial.hovered_index = None;
            cx.notify();
        }
    }

    pub fn radial_dial_back(&mut self, cx: &mut Context<Self>) {
        if let Some(ref mut dial) = self.state.radial_dial {
            dial.active_submenu = None;
            dial.hovered_index = None;
            cx.notify();
        }
    }

    pub fn radial_dial_set_hover(&mut self, idx: Option<usize>, cx: &mut Context<Self>) {
        if let Some(ref mut dial) = self.state.radial_dial
            && dial.hovered_index != idx
        {
            dial.hovered_index = idx;
            cx.notify();
        }
    }

    pub fn radial_dial_activate(&mut self, idx: usize, cx: &mut Context<Self>) {
        enum Pending {
            Submenu(String, Vec<crate::core::file_tools::ToolMenuEntry>),
            Action(Vec<PathBuf>, FileToolAction, bool),
            None,
        }
        let pending = match self.state.radial_dial.as_ref() {
            Some(dial) => match &dial.active_submenu {
                Some((_, children)) => match children.get(idx) {
                    Some(e) => Pending::Action(dial.paths.clone(), e.action.clone(), e.needs_dialog),
                    None => Pending::None,
                },
                None => match dial.root_nodes.get(idx) {
                    Some(crate::core::file_tools::RadialNode::Submenu {
                        label, children, ..
                    }) => Pending::Submenu(label.clone(), children.clone()),
                    Some(crate::core::file_tools::RadialNode::Action(e)) => {
                        Pending::Action(dial.paths.clone(), e.action.clone(), e.needs_dialog)
                    }
                    None => Pending::None,
                },
            },
            None => Pending::None,
        };
        match pending {
            Pending::Submenu(title, children) => self.radial_dial_enter_submenu(title, children, cx),
            Pending::Action(paths, action, needs_dialog) => {
                self.state.radial_dial = None;
                if needs_dialog {
                    self.open_file_tools_dialog(paths, action, cx);
                } else {
                    self.run_file_tool_action(paths, action, cx);
                }
            }
            Pending::None => {}
        }
    }

    /// Open the Filee parameter popover for a tool that needs user options.
    pub fn open_file_tools_dialog(
        &mut self,
        paths: Vec<PathBuf>,
        action: FileToolAction,
        cx: &mut Context<Self>,
    ) {
        self.state.radial_dial = None;
        self.state.active_dialog = Some(DialogType::FileTools {
            state: Box::new(FileToolsDialogState::new(paths, action)),
        });
        cx.notify();
    }

    pub fn update_file_tools_dialog(
        &mut self,
        f: impl FnOnce(&mut FileToolsDialogState),
        cx: &mut Context<Self>,
    ) {
        if let Some(DialogType::FileTools { ref mut state }) = self.state.active_dialog {
            f(state);
            cx.notify();
        }
    }

    /// Open the `hash-checker`-style multi-digest checksum verifier for `path`.
    pub fn open_hash_checker(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        use crate::ui::components::dialogs::hash_checker_dialog::HashCheckerDialogState;
        let next_req_id = match &self.state.active_dialog {
            Some(DialogType::HashChecker { state }) => state.request_id.wrapping_add(1),
            _ => 1u64,
        };
        self.state.active_dialog = Some(DialogType::HashChecker {
            state: Box::new(HashCheckerDialogState::new(path.clone(), next_req_id)),
        });
        cx.notify();

        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            let cancel = std::sync::atomic::AtomicBool::new(false);
            crate::core::hash_checker::compute_all_hashes(&path, &cancel)
        });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    if let Some(DialogType::HashChecker { ref mut state }) =
                        this.state.active_dialog
                        && state.request_id == next_req_id
                    {
                        state.loading = false;
                        match res {
                            Ok(report) => state.report = Some(report),
                            Err(e) => state.error = Some(e.to_string()),
                        }
                        cx.notify();
                    }
                });
            })
            .detach();
    }

    /// Execute a Filee-style local file tool action off the UI thread with Status Center feedback.
    pub fn run_file_tool_action(
        &mut self,
        paths: Vec<PathBuf>,
        action: FileToolAction,
        cx: &mut Context<Self>,
    ) {
        let progress_engine = self.state.progress_engine.clone();
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();

        let input_bytes: u64 = paths
            .iter()
            .filter_map(|p| std::fs::metadata(p).ok().map(|m| m.len()))
            .sum();

        cx.foreground_executor()
            .spawn(async move {
                use crate::core::progress::OpKind;
                let job_id = progress_engine
                    .start_job("Running local file tool…".to_string(), OpKind::Copy)
                    .await;
                let bg_res = async_cx
                    .background_executor()
                    .spawn(async move {
                        crate::core::file_tools::execute_tool_action(&paths, &action)
                    })
                    .await;

                match bg_res {
                    Ok(outputs) => {
                        progress_engine.complete_job(job_id).await;
                        let out_bytes: u64 = outputs
                            .iter()
                            .filter_map(|p| std::fs::metadata(p).ok().map(|m| m.len()))
                            .sum();
                        let base = if outputs.len() == 1 {
                            let name = outputs[0]
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_else(|| "output".to_string());
                            format!("Created {name}")
                        } else {
                            format!("Created {} output files", outputs.len())
                        };
                        let summary = if input_bytes > 0 && out_bytes > 0 && out_bytes < input_bytes
                        {
                            let pct = ((1.0 - (out_bytes as f64 / input_bytes as f64)) * 100.0)
                                .round() as u32;
                            format!(
                                "{base} ({} → {}, -{pct}%)",
                                crate::ui::views::helpers::format_size(input_bytes),
                                crate::ui::views::helpers::format_size(out_bytes),
                            )
                        } else {
                            base
                        };
                        let _ = weak.update(&mut async_cx, |this, cx| {
                            this.push_toast(summary, ToastSeverity::Success, cx);
                            this.refresh(cx);
                        });
                    }
                    Err(e) => {
                        let msg = e.to_string();
                        progress_engine.fail_job(job_id, msg.clone()).await;
                        let _ = weak.update(&mut async_cx, |this, cx| {
                            this.push_toast(msg, ToastSeverity::Warning, cx);
                        });
                    }
                }
            })
            .detach();
    }
}
