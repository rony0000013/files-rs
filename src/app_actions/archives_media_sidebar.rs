use super::*;

impl AppWindow {
    pub fn compress_selected_items(&mut self, cx: &mut Context<Self>) {
        let sources: Vec<std::path::PathBuf> = self
            .state
            .active_view()
            .selected_indices
            .iter()
            .filter_map(|&i| self.state.active_view().items.get(i))
            .map(|item| item.path.as_path().to_path_buf())
            .collect();
        let current_dir = self.state.active_view().primary_path.as_path().to_path_buf();
        let first_name = sources
            .first()
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "Archive".to_string());
        let destination = current_dir.join(format!("{}.zip", first_name));
        self.state.active_dialog = Some(crate::ui::components::dialogs::DialogType::CreateArchive {
            state: Box::new(
                crate::ui::dialog_services::archive_dialog::CreateArchiveState::new(
                    sources,
                    destination,
                ),
            ),
        });
        cx.notify();
    }

    pub fn extract_selected_archive(&mut self, cx: &mut Context<Self>) {
        // Check if user selected an archive item first
        if let Some(&idx) = self.state.active_view().selected_indices.iter().next()
            && let Some(item) = self.state.active_view().items.get(idx)
                && item.path.as_path().is_file()
                    && crate::storage::archive_service::ArchiveService::is_supported_archive(
                        item.path.as_path(),
                    )
                {
                    let archive_path = item.path.as_path().to_path_buf();
                    let current_dir = self.state.active_view().primary_path.as_path().to_path_buf();
                    self.open_decompress_dialog_for_path(archive_path, current_dir, cx);
                    return;
                }

        // Also support clicking Extract while browsing inside an archive
        let cur_path = self.state.active_view().primary_path.as_path().to_path_buf();
        if let Some((arch_path, _inner)) =
            crate::storage::archive_service::ArchiveService::split_archive_path(&cur_path)
        {
            let dest_dir = arch_path
                .parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|| std::path::PathBuf::from("."));
            self.open_decompress_dialog_for_path(arch_path, dest_dir, cx);
        }
    }

    /// Open the Fluent Extract Archive dialog and asynchronously scan entries & safety info.
    pub fn open_decompress_dialog_for_path(
        &mut self,
        archive_path: std::path::PathBuf,
        destination_dir: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        use crate::ui::components::dialogs::DialogType;
        use crate::ui::dialog_services::decompress_dialog::{ArchiveEntry, DecompressState};

        let mut init_state = DecompressState::new(archive_path.clone(), destination_dir);
        init_state.loading = true;
        init_state.compressed_size = std::fs::metadata(&archive_path).map(|m| m.len()).unwrap_or(0);

        self.state.active_dialog = Some(DialogType::DecompressArchive {
            state: Box::new(init_state),
        });
        cx.notify();

        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let scan_path = archive_path.clone();
        let bg = cx.background_executor().spawn(async move {
            crate::storage::archive_service::ArchiveService::list_entries_detailed(
                &scan_path,
                None,
            )
        });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    if let Some(DialogType::DecompressArchive { ref mut state }) =
                        this.state.active_dialog
                    {
                        if state.archive_path != archive_path {
                            return;
                        }
                        state.loading = false;
                        match res {
                            Ok(inv) => {
                                state.format_badge = inv.format.short_badge().to_string();
                                state.compressed_size = inv.compressed_size;
                                state.is_encrypted = inv.is_encrypted;

                                let mut top_names = std::collections::HashSet::new();
                                let entries: Vec<ArchiveEntry> = inv
                                    .entries
                                    .iter()
                                    .enumerate()
                                    .map(|(idx, e)| {
                                        if let Some(top) = e.relative_path.split('/').next()
                                            && !top.is_empty() {
                                                top_names.insert(top.to_string());
                                            }
                                        ArchiveEntry {
                                            index: idx,
                                            path: e.relative_path.clone(),
                                            is_dir: e.is_dir,
                                            size: e.size,
                                        }
                                    })
                                    .collect();
                                state.set_contents(entries);
                                // Extract into a subfolder cleanly when archive contains > 1 top-level entry
                                state.create_subfolder = top_names.len() > 1;
                                state.error = None;
                            }
                            Err(e) => {
                                state.error = Some(e.to_string());
                            }
                        }
                        cx.notify();
                    }
                });
            })
            .detach();
    }

    /// Open native Windows / OS folder picker to update the Extract dialog destination.
    pub fn browse_decompress_destination(&mut self, cx: &mut Context<Self>) {
        use crate::ui::components::dialogs::DialogType;
        let current = match &self.state.active_dialog {
            Some(DialogType::DecompressArchive { state }) => Some(state.destination.clone()),
            _ => return,
        };
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            crate::ui::dialog_services::decompress_dialog::pick_folder_native(current.as_deref())
        });
        cx.foreground_executor()
            .spawn(async move {
                if let Some(folder) = bg.await {
                    let _ = weak.update(&mut async_cx, |this, cx| {
                        if let Some(DialogType::DecompressArchive { ref mut state }) =
                            this.state.active_dialog
                        {
                            state.set_destination_path(folder);
                            state.error = None;
                            cx.notify();
                        }
                    });
                }
            })
            .detach();
    }

    /// Validate and execute archive extraction in background with ProgressEngine + zip-bomb protection.
    pub fn execute_decompress_dialog(&mut self, cx: &mut Context<Self>) {
        use crate::core::progress::OpKind;
        use crate::storage::archive_service::{
            ArchiveSafetyPolicy, ArchiveService, ExtractOptions, ExtractProgress,
        };
        use crate::ui::components::dialogs::DialogType;
        use futures::StreamExt;

        let (archive_path, destination, selected_set, create_subfolder, overwrite, open_dest, password) = {
            let Some(DialogType::DecompressArchive { ref mut state }) = self.state.active_dialog
            else {
                return;
            };
            state.sync_destination_from_text();
            if let Err(err_msg) = state.validate() {
                state.error = Some(err_msg);
                cx.notify();
                return;
            }
            let selected_set = if state.selected_entries.len() == state.contents.len()
                && !state.contents.is_empty()
            {
                None
            } else {
                let set: std::collections::HashSet<String> = state
                    .selected_entries
                    .iter()
                    .filter_map(|&idx| state.contents.get(idx))
                    .map(|e| e.path.clone())
                    .collect();
                Some(set)
            };
            (
                state.archive_path.clone(),
                state.destination.clone(),
                selected_set,
                state.create_subfolder,
                state.overwrite,
                state.open_destination,
                state.password.clone(),
            )
        };

        self.close_dialog(cx);

        let archive_name = archive_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("archive")
            .to_string();
        let progress_engine = self.state.progress_engine.clone();
        let bg_exec = cx.background_executor().clone();
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();

        cx.foreground_executor()
            .spawn(async move {
                let job_id = progress_engine
                    .start_job_with_meta(
                        format!("Extracting {}", archive_name),
                        OpKind::Extract,
                        Some(crate::core::path_util::FilesPath::new(destination.clone())),
                        0,
                    )
                    .await;
                let cancel_flag = progress_engine.cancel_flag(job_id);
                let opts = ExtractOptions {
                    archive_path: archive_path.clone(),
                    destination: destination.clone(),
                    selected_entries: selected_set,
                    create_subfolder,
                    overwrite,
                    password,
                    policy: ArchiveSafetyPolicy::default(),
                };

                let (prog_tx, mut prog_rx) = futures::channel::mpsc::unbounded::<ExtractProgress>();
                let bg = bg_exec.spawn(async move {
                    ArchiveService::extract_archive_with_options(
                        &opts,
                        |prog| {
                            let _ = prog_tx.unbounded_send(prog);
                        },
                        &cancel_flag,
                    )
                });

                while let Some(prog) = prog_rx.next().await {
                    progress_engine
                        .report_with_items(
                            job_id,
                            prog.bytes_done,
                            prog.bytes_total,
                            prog.entries_done as u64,
                            prog.entries_total as u64,
                            &prog.current_item,
                        )
                        .await;
                }

                match bg.await {
                    Ok(report) => {
                        progress_engine.complete_job(job_id).await;
                        let final_dest = report.final_destination.clone();
                        let count = report.extracted_files;
                        let _ = weak.update(&mut async_cx, |this, cx| {
                            this.state.status_center.push_notification(
                                format!("Extracted {}", archive_name),
                                format!(
                                    "{} files extracted to {}",
                                    count,
                                    final_dest.display()
                                ),
                                crate::ui::components::status_center::ToastSeverity::Success,
                                None,
                            );
                            if open_dest {
                                let pane = this.state.active_pane_focus();
                                this.navigate_pane(
                                    crate::core::path_util::FilesPath::new(final_dest),
                                    pane,
                                    cx,
                                );
                            } else {
                                this.refresh(cx);
                            }
                            cx.notify();
                        });
                    }
                    Err(e) => {
                        let msg = e.to_string();
                        progress_engine.fail_job(job_id, msg.clone()).await;
                        let _ = weak.update(&mut async_cx, |this, cx| {
                            this.state.status_center.push_notification(
                                format!("Extraction failed: {}", archive_name),
                                msg,
                                crate::ui::components::status_center::ToastSeverity::Error,
                                None,
                            );
                            cx.notify();
                        });
                    }
                }
            })
            .detach();
    }

    /// Load preview content & details cache for the currently selected item in the active pane.
    pub fn load_preview_for_selected_item(&mut self, cx: &mut Context<Self>) {
        let pane_focus = self.state.active_pane_focus();
        let selected_path = {
            let v = self.state.pane_view(pane_focus);
            v.selected_indices
                .iter()
                .next()
                .and_then(|&idx| v.items.get(idx))
                .map(|it| it.path.clone())
        };
        if let Some(p) = selected_path {
            self.load_preview_content(p.clone(), cx);
            self.update_details_cache_from_path(&p, cx);
        }
    }

    /// Toggle the Spacebar Peek Preview Modal (`QuickLook` / Finder Spacebar parity).
    pub fn toggle_peek_modal(&mut self, cx: &mut Context<Self>) {
        if self.state.main_view.show_peek_modal {
            self.close_peek_modal(cx);
            return;
        }
        let pane_focus = self.state.active_pane_focus();
        let has_items = !self.state.pane_view(pane_focus).items.is_empty();
        if !has_items {
            return;
        }
        // If no item is currently selected, select the focused or first visible item
        if self.state.pane_view(pane_focus).selected_indices.is_empty() {
            let visible = self.state.pane_view(pane_focus).visible_items_rc();
            let target_idx = self
                .state
                .pane_view(pane_focus)
                .last_clicked_index
                .or_else(|| visible.first().copied())
                .unwrap_or(0);
            self.select_item_in_pane(pane_focus, target_idx, false, false, cx);
        }
        self.state.main_view.show_peek_modal = true;
        self.load_preview_for_selected_item(cx);
        cx.notify();
    }

    pub fn close_peek_modal(&mut self, cx: &mut Context<Self>) {
        if self.state.main_view.show_peek_modal {
            self.state.main_view.show_peek_modal = false;
            self.state.main_view.peek_fullscreen = false;
            self.state.main_view.video_playing = false;
            cx.notify();
        }
    }

    pub fn open_peek_external_window(&mut self, cx: &mut Context<Self>) {
        self.state.main_view.show_peek_modal = false;
        self.state.main_view.peek_fullscreen = false;
        let (mica_enabled, mica_alt, transparent_window, backdrop_material) = {
            let s = self.state.settings.read(cx);
            let app = &s.config().appearance;
            (
                app.mica_enabled,
                app.mica_alt,
                app.transparent_window,
                app.backdrop_material.clone(),
            )
        };
        let fallback_w = f32::from(self.state.last_window_size.width).max(1060.0);
        let fallback_h = f32::from(self.state.last_window_size.height).max(740.0);
        let parent_view = cx.entity();
        cx.defer(move |cx| {
            let (disp_w, disp_h) = cx
                .displays()
                .first()
                .map(|d| {
                    let s = d.bounds().size;
                    (f32::from(s.width), f32::from(s.height))
                })
                .unwrap_or((fallback_w, fallback_h));
            let win_w = (disp_w * 0.72).clamp(900.0, 1920.0);
            let win_h = (disp_h * 0.78).clamp(640.0, 1240.0);
            let bounds = Bounds::centered(None, size(px(win_w), px(win_h)), cx);
            let window_background = if transparent_window {
                WindowBackgroundAppearance::Transparent
            } else if mica_enabled && mica_alt {
                WindowBackgroundAppearance::MicaAltBackdrop
            } else if mica_enabled {
                WindowBackgroundAppearance::MicaBackdrop
            } else if backdrop_material.eq_ignore_ascii_case("acrylic") {
                WindowBackgroundAppearance::Blurred
            } else {
                WindowBackgroundAppearance::Opaque
            };
            let opts = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(640.0), px(480.0))),
                titlebar: None,
                window_background,
                ..Default::default()
            };
            cx.open_window(opts, move |win, cx| {
                win.set_window_title("Preview");
                cx.new(|cx| crate::ui::components::dialogs_panels::PeekWindow::new(parent_view, cx))
            })
            .detach();
        });
        cx.notify();
    }

    pub fn peek_navigate_prev(&mut self, cx: &mut Context<Self>) {
        let pane_focus = self.state.active_pane_focus();
        let visual = self.state.pane_view(pane_focus).visual_order_items();
        if visual.is_empty() {
            return;
        }
        let cur_idx = self
            .state
            .pane_view(pane_focus)
            .selected_indices
            .iter()
            .next()
            .copied()
            .unwrap_or(visual[0]);
        let pos = visual.iter().position(|&i| i == cur_idx).unwrap_or(0);
        let prev_pos = if pos > 0 { pos - 1 } else { visual.len() - 1 };
        let next_idx = visual[prev_pos];
        self.select_item_in_pane(pane_focus, next_idx, false, false, cx);
        self.scroll_item_into_view(pane_focus, next_idx);
    }

    pub fn peek_navigate_next(&mut self, cx: &mut Context<Self>) {
        let pane_focus = self.state.active_pane_focus();
        let visual = self.state.pane_view(pane_focus).visual_order_items();
        if visual.is_empty() {
            return;
        }
        let cur_idx = self
            .state
            .pane_view(pane_focus)
            .selected_indices
            .iter()
            .next()
            .copied()
            .unwrap_or(visual[0]);
        let pos = visual.iter().position(|&i| i == cur_idx).unwrap_or(0);
        let next_pos = (pos + 1) % visual.len();
        let next_idx = visual[next_pos];
        self.select_item_in_pane(pane_focus, next_idx, false, false, cx);
        self.scroll_item_into_view(pane_focus, next_idx);
    }

    pub fn toggle_video_playback(&mut self, cx: &mut Context<Self>) {
        if let Some(player) = &self.state.video_player {
            if player.is_playing() || self.state.main_view.video_playing {
                player.pause();
                self.state.main_view.video_playing = false;
            } else {
                player.play();
                self.state.main_view.video_playing = true;
            }
        } else {
            self.state.main_view.video_playing = !self.state.main_view.video_playing;
        }
        cx.notify();
        if self.state.video_player.is_none() && self.state.main_view.video_playing {
            self.start_video_playback_loop(cx);
        }
    }

    pub(super) fn start_video_playback_loop(&mut self, cx: &mut Context<Self>) {
        let req_id = self.state.main_view.preview_request_id;
        let selected_path = self
            .state
            .main_view
            .selected_indices
            .iter()
            .next()
            .and_then(|&idx| self.state.main_view.items.get(idx))
            .map(|it| it.path.clone());
        let Some(video_path) = selected_path else {
            self.state.main_view.video_playing = false;
            return;
        };

        let mut async_cx = cx.to_async();
        let this_weak = cx.weak_entity();
        let bg_exec = cx.background_executor().clone();

        cx.foreground_executor()
            .spawn(async move {
                loop {
                    bg_exec.timer(std::time::Duration::from_millis(320)).await;
                    let mut should_continue = false;
                    let mut next_prog = 0.0f32;
                    let mut duration_secs = 120.0f64;
                    let mut base_poster = None;

                    let _ = this_weak.update(&mut async_cx, |this, cx| {
                        if !this.state.main_view.video_playing
                            || this.state.main_view.preview_request_id != req_id
                        {
                            this.state.main_view.video_playing = false;
                            return;
                        }
                        if let crate::ui::views::main_view::PreviewContent::Video(ref info) =
                            this.state.main_view.preview_content
                        {
                            duration_secs = info.duration_secs.unwrap_or(120.0).max(5.0);
                            base_poster = info.poster_path.clone();
                        } else {
                            this.state.main_view.video_playing = false;
                            return;
                        }
                        let step = (1.5 / duration_secs as f32).clamp(0.015, 0.08);
                        next_prog = this.state.main_view.video_progress + step;
                        if next_prog >= 1.0 {
                            next_prog = 0.0;
                        }
                        this.state.main_view.video_progress = next_prog;
                        should_continue = true;
                        cx.notify();
                    });

                    if !should_continue {
                        break;
                    }

                    let v_path = video_path.clone();
                    let target_ts = duration_secs * (next_prog as f64);
                    let frame_task = bg_exec.spawn(async move {
                        crate::storage::preview_service::extract_video_frame_at_timestamp(
                            &v_path,
                            target_ts,
                            duration_secs,
                            base_poster.as_deref(),
                        )
                    });
                    if let Some(new_frame) = frame_task.await {
                        let _ = this_weak.update(&mut async_cx, |this, cx| {
                            if this.state.main_view.preview_request_id == req_id
                                && let crate::ui::views::main_view::PreviewContent::Video(
                                    ref mut info,
                                ) = this.state.main_view.preview_content
                                {
                                    info.poster_path = Some(new_frame);
                                    cx.notify();
                                }
                        });
                    }
                }
            })
            .detach();
    }

    pub fn set_video_progress(&mut self, progress: f32, cx: &mut Context<Self>) {
        let clamped = progress.clamp(0.0, 1.0);
        self.state.main_view.video_progress = clamped;
        if let Some(player) = &self.state.video_player {
            player.seek(clamped);
        }
        cx.notify();

        let req_id = self.state.main_view.preview_request_id;
        let selected_path = self
            .state
            .main_view
            .selected_indices
            .iter()
            .next()
            .and_then(|&idx| self.state.main_view.items.get(idx))
            .map(|it| it.path.clone());
        let (duration_secs, base_poster) =
            if let crate::ui::views::main_view::PreviewContent::Video(ref info) =
                self.state.main_view.preview_content
            {
                (
                    info.duration_secs.unwrap_or(120.0).max(1.0),
                    info.poster_path.clone(),
                )
            } else {
                return;
            };
        let Some(video_path) = selected_path else {
            return;
        };

        let target_ts = duration_secs * (clamped as f64);
        let mut async_cx = cx.to_async();
        let this_weak = cx.weak_entity();
        let bg = cx.background_executor().spawn(async move {
            crate::storage::preview_service::extract_video_frame_at_timestamp(
                &video_path,
                target_ts,
                duration_secs,
                base_poster.as_deref(),
            )
        });
        cx.foreground_executor()
            .spawn(async move {
                if let Some(frame_path) = bg.await {
                    this_weak
                        .update(&mut async_cx, |this, cx| {
                            if this.state.main_view.preview_request_id == req_id
                                && let crate::ui::views::main_view::PreviewContent::Video(
                                    ref mut info,
                                ) = this.state.main_view.preview_content
                                {
                                    info.poster_path = Some(frame_path);
                                    cx.notify();
                                }
                        })
                        .ok();
                }
            })
            .detach();
    }

    pub fn step_video_time(&mut self, delta_secs: f64, cx: &mut Context<Self>) {
        let total = if let crate::ui::views::main_view::PreviewContent::Video(ref info) =
            self.state.main_view.preview_content
        {
            info.duration_secs.unwrap_or(120.0).max(5.0)
        } else {
            120.0
        };
        let delta_prog = (delta_secs / total) as f32;
        let next = (self.state.main_view.video_progress + delta_prog).clamp(0.0, 1.0);
        self.set_video_progress(next, cx);
    }

    pub fn toggle_video_mute(&mut self, cx: &mut Context<Self>) {
        self.state.main_view.video_muted = !self.state.main_view.video_muted;
        if let Some(player) = &self.state.video_player {
            player.set_muted(self.state.main_view.video_muted);
        }
        cx.notify();
    }

    /// Navigate to a specific 1-based page in the visual PDF previewer.
    pub fn pdf_select_page(&mut self, page_num: u32, cx: &mut Context<Self>) {
        let req_id = self.state.main_view.preview_request_id;
        let selected_path = self
            .state
            .main_view
            .selected_indices
            .iter()
            .next()
            .and_then(|&idx| self.state.main_view.items.get(idx))
            .map(|it| it.path.clone());
        let Some(path) = selected_path else {
            return;
        };
        let mut async_cx = cx.to_async();
        let this_weak = cx.weak_entity();
        let bg = cx.background_executor().spawn(async move {
            crate::storage::preview_service::extract_pdf_page_preview(&path, page_num)
        });
        cx.foreground_executor()
            .spawn(async move {
                if let Ok(info) = bg.await {
                    this_weak
                        .update(&mut async_cx, |this, cx| {
                            if this.state.main_view.preview_request_id == req_id {
                                this.state.main_view.preview_content =
                                    crate::ui::views::main_view::PreviewContent::Pdf(info);
                                cx.notify();
                            }
                        })
                        .ok();
                }
            })
            .detach();
    }

    pub fn pdf_prev_page(&mut self, cx: &mut Context<Self>) {
        if let crate::ui::views::main_view::PreviewContent::Pdf(ref info) =
            self.state.main_view.preview_content
            && info.current_page > 1 {
                let target = info.current_page - 1;
                self.pdf_select_page(target, cx);
            }
    }

    pub fn pdf_next_page(&mut self, cx: &mut Context<Self>) {
        if let crate::ui::views::main_view::PreviewContent::Pdf(ref info) =
            self.state.main_view.preview_content
            && info.current_page < info.page_count {
                let target = info.current_page + 1;
                self.pdf_select_page(target, cx);
            }
    }

    /// Switch the active sheet tab (`.xlsx`/`.ods`), slide (`.pptx`/`.odp`), or page (`.docx`/`.odt`/`.epub`).
    pub fn office_select_index(&mut self, target_idx: usize, cx: &mut Context<Self>) {
        let req_id = self.state.main_view.preview_request_id;
        let selected_path = self
            .state
            .main_view
            .selected_indices
            .iter()
            .next()
            .and_then(|&idx| self.state.main_view.items.get(idx))
            .map(|it| it.path.clone());
        let Some(path) = selected_path else {
            return;
        };
        let (_, ext) = crate::storage::preview_service::detect_mime_and_extension(&path);
        let mut async_cx = cx.to_async();
        let this_weak = cx.weak_entity();
        let bg = cx.background_executor().spawn(async move {
            crate::storage::preview_service::extract_office_visual_preview(&path, &ext, target_idx)
        });
        cx.foreground_executor()
            .spawn(async move {
                if let Ok(info) = bg.await {
                    this_weak
                        .update(&mut async_cx, |this, cx| {
                            if this.state.main_view.preview_request_id == req_id {
                                this.state.main_view.preview_content =
                                    crate::ui::views::main_view::PreviewContent::OfficeVisual(info);
                                cx.notify();
                            }
                        })
                        .ok();
                }
            })
            .detach();
    }

    /// Refresh mounted drives and cloud drives off the UI thread, updating Home view
    /// capacity bars and Sidebar drive metadata only when something meaningfully changed.
    pub fn refresh_drives_async(&mut self, cx: &mut Context<Self>) {
        #[cfg(windows)]
        {
            let mut async_cx = cx.to_async();
            let weak = cx.weak_entity();
            let bg = cx.background_executor().spawn(async move {
                let drives = crate::platform::windows::drive_service::enumerate_drives();
                let cloud = crate::platform::windows::cloud_drive_service::enumerate_cloud_drives();
                (drives, cloud)
            });
            cx.foreground_executor()
                .spawn(async move {
                    let (drives, cloud) = bg.await;
                    let _ = weak.update(&mut async_cx, |this, cx| {
                        let prev = &this.state.main_view.cached_drives;
                        let changed = prev.len() != drives.len()
                            || prev.iter().zip(drives.iter()).any(|(a, b)| {
                                a.root != b.root
                                    || a.total_bytes != b.total_bytes
                                    || a.free_bytes.abs_diff(b.free_bytes) >= 1_048_576
                                    || a.label != b.label
                            });
                        this.state.main_view.cached_drives = drives.clone();
                        this.state.secondary_view.cached_drives = drives.clone();
                        this.state.sidebar.refresh_drives_and_cloud(&drives, &cloud);
                        if changed {
                            cx.notify();
                        }
                    });
                })
                .detach();
        }
        #[cfg(not(windows))]
        let _ = cx;
    }

    pub fn hydrate_sidebar_and_drives_async(
        &mut self,
        is_primary_launch_window: bool,
        cx: &mut Context<Self>,
    ) {
        #[cfg(windows)]
        {
            let mut async_cx = cx.to_async();
            let weak = cx.weak_entity();
            let bg = cx.background_executor().spawn(async move {
                let drives = crate::platform::windows::drive_service::enumerate_drives();
                let cloud =
                    crate::platform::windows::cloud_drive_service::enumerate_cloud_drives();
                let (wsl_distros, wsl_running) =
                    crate::platform::windows::wsl_service::enumerate_wsl_distros_with_running();
                let qa_pins = crate::platform::windows::quick_access_service::enumerate_quick_access_pinned_dirs();
                crate::platform::windows::quick_access_service::update_quick_access_cache(
                    qa_pins.clone(),
                );
                let mtp_devices =
                    crate::platform::windows::mtp_device_service::MtpDeviceService::enumerate_devices()
                        .unwrap_or_default();
                let mut net_svc =
                    crate::core::network_locations_service::NetworkLocationsService::new();
                let net_locations = net_svc.enumerate();
                (drives, cloud, wsl_distros, wsl_running, qa_pins, mtp_devices, net_locations)
            });
            cx.foreground_executor()
                .spawn(async move {
                    let (drives, cloud, wsl_distros, wsl_running, qa_pins, mtp_devices, net_locations) = bg.await;
                    let should_index_drives = weak
                        .update(&mut async_cx, |this, cx| {
                            this.state.main_view.cached_drives = drives.clone();
                            this.state.secondary_view.cached_drives = drives.clone();
                            let cfg = this.state.settings.read(cx).config.clone();
                            this.state.sidebar.apply_async_hydration(
                                &cfg,
                                &drives,
                                &cloud,
                                &wsl_distros,
                                wsl_running,
                                &qa_pins,
                            );
                            this.state
                                .sidebar
                                .apply_mtp_and_network_items(&mtp_devices, &net_locations);
                            this.load_sidebar_shell_icons(cx);
                            cx.notify();
                            is_primary_launch_window && cfg.view.index_all_drives_folder_sizes
                        })
                        .unwrap_or(false);

                    if should_index_drives {
                        async_cx
                            .background_executor()
                            .timer(std::time::Duration::from_secs(5))
                            .await;
                        let _ = weak.update(&mut async_cx, |this, cx| {
                            this.trigger_index_all_drives(false, cx);
                        });
                    }
                })
                .detach();
        }
        #[cfg(not(windows))]
        {
            let _ = (is_primary_launch_window, cx);
        }
    }

    pub fn start_wsl_distro(&mut self, name: String, navigate_after: bool, cx: &mut Context<Self>) {
        let key = name.to_ascii_lowercase();
        if !self.state.sidebar.wsl_busy.insert(key.clone()) {
            return;
        }
        if navigate_after {
            self.push_toast(
                format!("Starting WSL distro '{}'...", name),
                crate::ui::components::status_center::ToastSeverity::Info,
                cx,
            );
        } else {
            cx.notify();
        }
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let name_bg = name.clone();
        let bg = cx.background_executor().spawn(async move {
            crate::platform::windows::wsl_service::start_wsl_distro(&name_bg)
        });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    this.state.sidebar.wsl_busy.remove(&key);
                    match res {
                        Ok(()) => {
                            this.state.sidebar.wsl_running.insert(key);
                            if navigate_after {
                                let root = crate::ui::components::sidebar_state::wsl_distro_root(&name);
                                this.navigate(root, cx);
                            } else {
                                this.push_toast(
                                    format!("Started WSL distro '{}'", name),
                                    crate::ui::components::status_center::ToastSeverity::Success,
                                    cx,
                                );
                            }
                        }
                        Err(e) => {
                            this.push_toast(
                                e.to_string(),
                                crate::ui::components::status_center::ToastSeverity::Error,
                                cx,
                            );
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
    }

    pub fn stop_wsl_distro(&mut self, name: String, cx: &mut Context<Self>) {
        let key = name.to_ascii_lowercase();
        if !self.state.sidebar.wsl_busy.insert(key.clone()) {
            return;
        }
        cx.notify();
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let name_bg = name.clone();
        let bg = cx.background_executor().spawn(async move {
            crate::platform::windows::wsl_service::stop_wsl_distro(&name_bg)
        });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    this.state.sidebar.wsl_busy.remove(&key);
                    match res {
                        Ok(()) => {
                            this.state.sidebar.wsl_running.remove(&key);
                            this.push_toast(
                                format!("Stopped WSL distro '{}'", name),
                                crate::ui::components::status_center::ToastSeverity::Info,
                                cx,
                            );
                        }
                        Err(e) => {
                            this.push_toast(
                                e.to_string(),
                                crate::ui::components::status_center::ToastSeverity::Error,
                                cx,
                            );
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
    }

    /// Synchronize all sidebar visibility, collapsed, width, section order/collapse,
    /// hidden sections, and expanded folder tree paths into `SettingsModel` and persist.
    pub fn sync_sidebar_config(&mut self, cx: &mut Context<Self>) {
        let sidebar_visible = self.state.sidebar_visible;
        let sidebar_collapsed = self.state.sidebar.collapsed;
        let sidebar_width = if sidebar_collapsed {
            if self.state.sidebar.previous_width
                >= crate::ui::constants::UiConstants::SIDEBAR_WIDTH_MIN_RAW as f32
            {
                Some(self.state.sidebar.previous_width)
            } else {
                None
            }
        } else {
            Some(self.state.sidebar.width)
        };
        let section_order: Vec<String> = self
            .state
            .sidebar
            .section_display_order
            .iter()
            .map(|id| format!("{:?}", id))
            .collect();
        let hidden_sections: Vec<String> = self
            .state
            .sidebar
            .hidden_sections
            .iter()
            .map(|id| format!("{:?}", id))
            .collect();
        let mut section_collapsed = std::collections::HashMap::new();
        for section in &self.state.sidebar.sections {
            section_collapsed.insert(format!("{:?}", section.id), section.collapsed);
        }
        let expanded_paths: Vec<String> = self
            .state
            .sidebar
            .expanded_paths
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        let pinned_locations = self.state.sidebar.pinned_paths_ordered();
        let section_item_order = self.state.sidebar.section_item_orders_map();

        let settings = self.state.settings.clone();
        settings.update(cx, |s, _cx| {
            s.config.sidebar.sidebar_visible = sidebar_visible;
            s.config.sidebar.sidebar_collapsed = sidebar_collapsed;
            if let Some(w) = sidebar_width {
                s.config.sidebar.sidebar_width = Some(w);
            }
            s.config.sidebar.section_order = Some(section_order);
            s.config.sidebar.hidden_sections = Some(hidden_sections);
            s.config.sidebar.section_collapsed = Some(section_collapsed);
            s.config.sidebar.expanded_paths = expanded_paths;
            s.config.sidebar.section_item_order = section_item_order;
            if !pinned_locations.is_empty() {
                s.config.sidebar.pinned_locations = pinned_locations;
            }
            let _ = s.config.save();
        });
    }

    /// Move a pinned sidebar item up (`delta = -1`) or down (`delta = 1`) and persist.
    pub fn move_pinned_item(&mut self, path: &FilesPath, delta: isize, cx: &mut Context<Self>) {
        let Some(sec_idx) = self
            .state
            .sidebar
            .sections
            .iter()
            .position(|s| s.id == crate::ui::components::sidebar_state::SectionId::Favorites)
        else {
            return;
        };
        let Some(item_idx) = self.state.sidebar.sections[sec_idx].items.iter().position(|it| {
            matches!(
                &it.id,
                crate::ui::components::sidebar_state::SidebarItemId::Pinned(p) if p == path
            )
        }) else {
            return;
        };
        let target = item_idx as isize + delta;
        if target < 0 || target >= self.state.sidebar.sections[sec_idx].items.len() as isize {
            return;
        }
        self.state.sidebar.swap_items(
            crate::ui::components::sidebar_state::SectionId::Favorites,
            item_idx,
            target as usize,
        );
        self.sync_sidebar_config(cx);
        cx.notify();
    }

    /// Lazily load immediate subfolders for an expanded sidebar tree node.
    pub fn load_sidebar_tree_children(&mut self, path: FilesPath, cx: &mut Context<Self>) {
        if self.state.sidebar.tree_children.contains_key(&path)
            || self.state.sidebar.tree_loading.contains(&path)
        {
            return;
        }

        self.state.sidebar.tree_loading.insert(path.clone());

        let mut async_cx = cx.to_async();
        let weak = cx.weak_entity();
        let target_path = path.clone();

        let bg = cx.background_executor().spawn(async move {
            let mut children = Vec::new();
            let Ok(entries) = std::fs::read_dir(path.as_path()) else {
                return children;
            };
            for entry in entries.flatten() {
                if !entry.file_type().is_ok_and(|ft| ft.is_dir()) {
                    continue;
                }
                let label = entry.file_name().to_string_lossy().into_owned();
                if label.eq_ignore_ascii_case("$RECYCLE.BIN")
                    || label.eq_ignore_ascii_case("System Volume Information")
                {
                    continue;
                }
                let sub_path = entry.path();
                let has_subfolders = std::fs::read_dir(&sub_path).is_ok_and(|sub_entries| {
                    sub_entries
                        .flatten()
                        .any(|sub_entry| sub_entry.file_type().is_ok_and(|ft| ft.is_dir()))
                });
                children.push(crate::ui::components::sidebar_state::SidebarTreeChild {
                    path: FilesPath::from(sub_path),
                    label,
                    has_subfolders,
                });
            }
            children.sort_by(|a, b| crate::ui::views::helpers::natural_cmp(&a.label, &b.label));
            children
        });

        cx.foreground_executor()
            .spawn(async move {
                let children = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    this.state.sidebar.tree_loading.remove(&target_path);
                    this.state.sidebar.tree_children.insert(target_path, children);
                    this.load_sidebar_shell_icons(cx);
                    cx.notify();
                });
            })
            .detach();
    }

    /// Toggle expansion of a directory node in the sidebar tree and lazily load its immediate subfolders.
    pub fn toggle_sidebar_item_expand(&mut self, path: FilesPath, cx: &mut Context<Self>) {
        if self.state.sidebar.expanded_paths.remove(&path) {
            self.sync_sidebar_config(cx);
            cx.notify();
            return;
        }

        self.state.sidebar.expanded_paths.insert(path.clone());
        self.sync_sidebar_config(cx);
        self.load_sidebar_tree_children(path, cx);
        cx.notify();
    }

    /// Snapshot current tabs & dual-pane layout into a named workspace.
    pub fn save_named_workspace(&mut self, name: String, cx: &mut Context<Self>) {
        let trimmed = name.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        let nav = self.state.navigation.read(cx);
        let tabs: Vec<crate::config::config::TabSession> = nav
            .tabs
            .tabs
            .iter()
            .map(|t| crate::config::config::TabSession {
                path: t.path.to_string_lossy().into_owned(),
                view_mode: t.view_mode,
                zoom_level: t.zoom_level,
                secondary_pane_path: t
                    .secondary_pane_path
                    .as_ref()
                    .map(|p| p.to_string_lossy().into_owned()),
            })
            .collect();
        let active_tab_index = nav.tabs.active_tab_index;
        let pane_layout = match nav.pane_layout {
            crate::core::navigation_manager::PaneLayout::Horizontal
            | crate::core::navigation_manager::PaneLayout::DualHorizontal => {
                "horizontal".to_string()
            }
            crate::core::navigation_manager::PaneLayout::Vertical
            | crate::core::navigation_manager::PaneLayout::DualVertical => "vertical".to_string(),
            crate::core::navigation_manager::PaneLayout::Single => "single".to_string(),
        };
        let active_pane = match nav.active_pane {
            crate::core::navigation_manager::PaneFocus::Secondary => "secondary".to_string(),
            crate::core::navigation_manager::PaneFocus::Primary => "primary".to_string(),
        };
        let ws = crate::config::config::NamedWorkspace {
            name: trimmed.clone(),
            tabs,
            active_tab_index,
            pane_layout,
            active_pane,
        };
        let settings_entity = self.state.settings.clone();
        settings_entity.update(cx, |s, _| {
            s.config
                .session
                .saved_workspaces
                .retain(|w| !w.name.eq_ignore_ascii_case(&trimmed));
            s.config.session.saved_workspaces.push(ws);
        });
        let _ = settings_entity.read(cx).config().save();
        self.push_toast(
            format!("Saved workspace '{}'", trimmed),
            crate::ui::components::status_center::ToastSeverity::Success,
            cx,
        );
    }

    /// Restore a previously saved named workspace by name.
    pub fn restore_named_workspace(&mut self, name: &str, cx: &mut Context<Self>) {
        let ws = self
            .state
            .settings
            .read(cx)
            .config
            .session
            .saved_workspaces
            .iter()
            .find(|w| w.name.eq_ignore_ascii_case(name))
            .cloned();
        let Some(ws) = ws else {
            return;
        };
        if ws.tabs.is_empty() {
            return;
        }
        let new_tabs: Vec<crate::core::navigation_manager::TabState> = ws
            .tabs
            .iter()
            .map(|t| {
                let path = FilesPath::new(&t.path);
                let mut ts = crate::core::navigation_manager::TabState::new_with_zoom(
                    path,
                    t.view_mode,
                    t.zoom_level,
                );
                ts.secondary_pane_path = t
                    .secondary_pane_path
                    .as_ref()
                    .map(FilesPath::new);
                ts
            })
            .collect();
        let active_index = ws.active_tab_index.min(new_tabs.len() - 1);
        let pane_layout = match ws.pane_layout.as_str() {
            "horizontal" => crate::core::navigation_manager::PaneLayout::DualHorizontal,
            "vertical" => crate::core::navigation_manager::PaneLayout::DualVertical,
            _ => crate::core::navigation_manager::PaneLayout::Single,
        };
        let active_pane = match ws.active_pane.as_str() {
            "secondary" => crate::core::navigation_manager::PaneFocus::Secondary,
            _ => crate::core::navigation_manager::PaneFocus::Primary,
        };

        self.state.navigation.update(cx, |nav, _| {
            nav.tabs.tabs = new_tabs;
            nav.tabs.active_tab_index = active_index;
            nav.tabs.closed_tabs.clear();
            nav.pane_layout = pane_layout;
            nav.active_pane = active_pane;
        });
        self.state.main_view.pane_type = match pane_layout {
            crate::core::navigation_manager::PaneLayout::Single => {
                crate::ui::views::main_view::PaneType::Single
            }
            _ => crate::ui::views::main_view::PaneType::Dual,
        };
        self.sync_active_tab_to_views(cx);
        if self.state.main_view.pane_type == crate::ui::views::main_view::PaneType::Dual {
            self.sync_secondary_pane_on_split(cx);
        }
        self.push_toast(
            format!("Restored workspace '{}'", ws.name),
            crate::ui::components::status_center::ToastSeverity::Info,
            cx,
        );
    }

    /// Delete a saved named workspace by name.
    pub fn delete_named_workspace(&mut self, name: &str, cx: &mut Context<Self>) {
        let settings_entity = self.state.settings.clone();
        settings_entity.update(cx, |s, _| {
            s.config
                .session
                .saved_workspaces
                .retain(|w| !w.name.eq_ignore_ascii_case(name));
        });
        let _ = settings_entity.read(cx).config().save();
        cx.notify();
    }

    /// Launch sequential playback of selected media files via `PlayAllService`.
    pub fn play_all_selected(
        &mut self,
        paths: Vec<std::path::PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let fps: Vec<FilesPath> = paths.into_iter().map(FilesPath::from).collect();
        let count = crate::core::play_all_service::PlayAllService::get_media_file_count(&fps);
        if count == 0 {
            self.push_toast(
                "No media files selected".to_string(),
                crate::ui::components::status_center::ToastSeverity::Info,
                cx,
            );
            return;
        }
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            let svc = crate::core::play_all_service::PlayAllService::new();
            crate::core::transfer::io_handle().block_on(svc.play_all(
                &fps,
                crate::core::play_all_service::PlaybackMode::Sequential,
            ))
        });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| match res {
                    Ok(info) => this.push_toast(
                        format!("Playing {} media file(s)", info.files_queued),
                        crate::ui::components::status_center::ToastSeverity::Success,
                        cx,
                    ),
                    Err(e) => this.push_toast(
                        format!("Play All failed: {e}"),
                        crate::ui::components::status_center::ToastSeverity::Warning,
                        cx,
                    ),
                });
            })
            .detach();
    }

    /// Open the native Windows Format Drive dialog off-thread (`FormatDriveService`).
    pub fn format_drive_action(&mut self, drive_letter: char, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            let svc = crate::platform::windows::format_drive_service::FormatDriveService::new();
            crate::core::transfer::io_handle().block_on(svc.open_format_dialog(drive_letter))
        });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| match res {
                    Ok(r) if r.success => {}
                    Ok(r) => {
                        if let Some(msg) = r.error_message {
                            this.push_toast(
                                msg,
                                crate::ui::components::status_center::ToastSeverity::Warning,
                                cx,
                            );
                        }
                    }
                    Err(e) => this.push_toast(
                        format!("Format Drive failed: {e}"),
                        crate::ui::components::status_center::ToastSeverity::Warning,
                        cx,
                    ),
                });
            })
            .detach();
    }

    /// Launch an executable as a different user (`RunAsAnotherUserService`).
    pub fn run_as_different_user_action(
        &mut self,
        path: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            let svc = crate::platform::windows::run_as_service::RunAsAnotherUserService::new();
            crate::core::transfer::io_handle()
                .block_on(svc.run_as_different_user(&path, &[], None))
        });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| match res {
                    Ok(r) if r.success => {}
                    Ok(r) => this.push_toast(
                        r.error_message
                            .unwrap_or_else(|| "Run as different user failed".to_string()),
                        crate::ui::components::status_center::ToastSeverity::Warning,
                        cx,
                    ),
                    Err(e) => this.push_toast(
                        format!("Run as different user failed: {e}"),
                        crate::ui::components::status_center::ToastSeverity::Warning,
                        cx,
                    ),
                });
            })
            .detach();
    }

    /// Pin an item or folder to the Windows Start Menu (`StartMenuPinService`).
    pub fn pin_to_start_action(&mut self, path: std::path::PathBuf, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            let fp = FilesPath::from(path);
            crate::core::transfer::io_handle()
                .block_on(crate::platform::windows::start_menu_pin_service::StartMenuPinService::pin_to_start(&fp))
        });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| match res {
                    Ok(()) => this.push_toast(
                        "Pinned to Start".to_string(),
                        crate::ui::components::status_center::ToastSeverity::Success,
                        cx,
                    ),
                    Err(e) => this.push_toast(
                        format!("Pin to Start failed: {e}"),
                        crate::ui::components::status_center::ToastSeverity::Warning,
                        cx,
                    ),
                });
            })
            .detach();
    }

    /// Lock a BitLocker-protected drive off-thread (`BitLockerService::lock_drive`).
    pub fn bitlocker_lock_drive_action(&mut self, drive_letter: char, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            crate::platform::windows::bitlocker_service::BitLockerService::lock_drive(drive_letter)
        });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| match res {
                    Ok(()) => this.push_toast(
                        format!("Locked drive {drive_letter}:"),
                        crate::ui::components::status_center::ToastSeverity::Success,
                        cx,
                    ),
                    Err(e) => this.push_toast(
                        format!("BitLocker lock failed: {e}"),
                        crate::ui::components::status_center::ToastSeverity::Warning,
                        cx,
                    ),
                });
            })
            .detach();
    }

    /// Create a new file from a Windows Shell "New" template (`ShellNewService`).
    pub fn create_from_shell_template(
        &mut self,
        extension: String,
        _filename: String,
        cx: &mut Context<Self>,
    ) {
        let dir = self.state.active_view().primary_path.clone();
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            let svc = crate::platform::windows::shell_new_service::ShellNewService::new();
            let tpl = svc
                .get_template_by_extension(&extension)
                .ok_or_else(|| anyhow::anyhow!("No Shell New template for .{extension}"))?;
            crate::core::transfer::io_handle()
                .block_on(svc.create_from_template(&dir, &tpl))
        });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| match res {
                    Ok(_) => this.refresh(cx),
                    Err(e) => this.push_toast(
                        format!("Template create failed: {e}"),
                        crate::ui::components::status_center::ToastSeverity::Warning,
                        cx,
                    ),
                });
            })
            .detach();
    }

    /// Install a font, certificate, or INF driver using `InstallService` off-thread.
    pub fn install_package_action(&mut self, path: std::path::PathBuf, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            let svc = crate::platform::windows::install_service::InstallService::new();
            crate::core::transfer::io_handle().block_on(svc.install(&path))
        });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| match res {
                    Ok(r) if r.success => this.push_toast(
                        "Package installed".to_string(),
                        crate::ui::components::status_center::ToastSeverity::Success,
                        cx,
                    ),
                    Ok(r) => this.push_toast(
                        r.error_message
                            .unwrap_or_else(|| "Install failed".to_string()),
                        crate::ui::components::status_center::ToastSeverity::Warning,
                        cx,
                    ),
                    Err(e) => this.push_toast(
                        format!("Install failed: {e}"),
                        crate::ui::components::status_center::ToastSeverity::Warning,
                        cx,
                    ),
                });
            })
            .detach();
    }

    /// Run a PowerShell `.ps1` script in a visible terminal (`Files-community v4.4 RunWithPowershellAction`).
    pub fn run_with_powershell_action(
        &mut self,
        path: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        #[cfg(windows)]
        {
            let _ = cx;
            let _ = std::process::Command::new("powershell.exe")
                .args(["-NoExit", "-ExecutionPolicy", "Bypass", "-File"])
                .arg(&path)
                .spawn();
        }
        #[cfg(not(windows))]
        {
            let _ = path;
            self.push_toast(
                "Run with PowerShell is only supported on Windows".to_string(),
                crate::ui::components::status_center::ToastSeverity::Info,
                cx,
            );
        }
    }

    /// Smart-extract an archive: extracts directly into parent if it has 1 top-level root entry,
    /// otherwise extracts into `<parent>/<raw_file_stem>/` (`Files-community DecompressArchiveHereSmart`).
    pub fn extract_archive_here_smart(
        &mut self,
        archive: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        let Some(parent) = archive.parent().map(|p| p.to_path_buf()) else {
            return;
        };
        let raw_stem = archive
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "extracted".to_string());
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            use crate::storage::archive_service::{
                ArchiveSafetyPolicy, ArchiveService, ExtractOptions,
            };
            let inv = ArchiveService::list_entries_detailed(&archive, None)?;
            let mut roots = std::collections::HashSet::new();
            for e in inv.entries.iter() {
                if let Some(first) = e.relative_path.split(['/', '\\']).find(|seg| !seg.is_empty()) {
                    roots.insert(first.to_string());
                }
            }
            let dest = if roots.len() <= 1 {
                parent
            } else {
                parent.join(&raw_stem)
            };
            let _ = std::fs::create_dir_all(&dest);
            let opts = ExtractOptions {
                archive_path: archive,
                destination: dest.clone(),
                selected_entries: None,
                create_subfolder: false,
                overwrite: false,
                password: None,
                policy: ArchiveSafetyPolicy::default(),
            };
            let cancel = std::sync::atomic::AtomicBool::new(false);
            ArchiveService::extract_archive_with_options(&opts, |_| {}, &cancel)?;
            Ok::<_, anyhow::Error>(dest)
        });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| match res {
                    Ok(dest) => {
                        this.push_toast(
                            format!("Extracted to {}", dest.display()),
                            crate::ui::components::status_center::ToastSeverity::Success,
                            cx,
                        );
                        this.refresh(cx);
                    }
                    Err(e) => this.push_toast(
                        format!("Smart extract failed: {e}"),
                        crate::ui::components::status_center::ToastSeverity::Warning,
                        cx,
                    ),
                });
            })
            .detach();
    }
}
