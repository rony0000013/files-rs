use super::*;

impl AppWindow {
    pub fn dismiss_splash(&mut self, cx: &mut Context<Self>) {
        self.state.splash_state.visible = false;
        cx.notify();
    }

    /// Live-preview a thumbnail cache limit change during slider drag without hitting disk on every pixel.
    pub fn preview_thumbnail_cache_limit(&mut self, limit: u32, cx: &mut Context<Self>) {
        let clamped = limit.clamp(1024, 32_768);
        self.state.settings.update(cx, |s, _| {
            s.config.experimental.thumbnail_cache_size_limit = clamped;
        });
        cx.notify();
    }

    /// Scan the on-disk thumbnail cache count and total size in a background thread.
    pub fn refresh_thumbnail_disk_stats(&mut self, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx
            .background_executor()
            .spawn(async move { crate::app_state::cached_icon_disk_stats() });
        cx.foreground_executor()
            .spawn(async move {
                let (count, bytes) = bg.await;
                let _ = weak.update(&mut async_cx, |app, cx| {
                    app.state.settings_ui.disk_thumb_count = count;
                    app.state.settings_ui.disk_thumb_bytes = bytes;
                    cx.notify();
                });
            })
            .detach();
    }

    /// Dynamically update the thumbnail cache limits across RAM LRU, GPU texture cache,
    /// and schedule background disk pruning when reducing the limit.
    pub fn apply_thumbnail_cache_limit(&mut self, limit: u32, cx: &mut Context<Self>) {
        let clamped = limit.clamp(512, 50_000);
        self.state.settings.update(cx, |s, _| {
            s.config.experimental.thumbnail_cache_size_limit = clamped;
        });
        self.save_config_async(cx);
        if let Ok(mut cache) = self.state.icon_cache.lock()
            && let Some(nz) = std::num::NonZeroUsize::new(clamped as usize)
        {
            while cache.len() > clamped as usize {
                if let Some((evicted_path, _)) = cache.pop_lru()
                    && let Some(parent) = evicted_path.as_path().parent()
                {
                    let mut idx = self.state.icon_dir_index.lock();
                    if let Some(set) = idx.get_mut(parent) {
                        set.remove(&evicted_path);
                        if set.is_empty() {
                            idx.remove(parent);
                        }
                    }
                } else {
                    break;
                }
            }
            cache.resize(nz);
        }
        self.state.thumbnail_cache.set_capacity(clamped as usize);
        if let Some(img_cache) = self.state.image_cache.clone() {
            let gpu_cap =
                crate::ui::components::bounded_image_cache::gpu_cache_capacity_for_limit(clamped);
            img_cache.update(cx, |c, cx| {
                c.set_max_entries(gpu_cap, None, cx);
            });
        }
        let max_disk = clamped as usize;
        std::thread::spawn(move || {
            crate::app_state::prune_disk_thumbnail_cache(max_disk);
        });
        cx.notify();
    }

    /// Compute prioritized item indices visible in a pane's viewport (converting Grid View
    /// row indices into underlying `items` indices via `items_per_row` and `visible_items_rc()`).
    pub(super) fn viewport_item_indices(
        view_state: &crate::ui::views::main_view::MainViewState,
        pane_w: f32,
        lookahead_items: usize,
    ) -> (Vec<usize>, Vec<usize>) {
        let visible_rc = view_state.visible_items_rc();
        let total_vis = visible_rc.len();
        if total_vis == 0 {
            return (Vec::new(), Vec::new());
        }
        let (top_row, bottom_row) = {
            let base = &view_state.uniform_list_scroll_handle.0.borrow().base_handle;
            (base.top_item(), base.bottom_item())
        };
        let is_grid = view_state.view_mode == crate::config::config::ViewMode::Grid;
        let cols = if is_grid {
            crate::ui::views::main_view::MainViewState::grid_columns_for_width(
                pane_w,
                view_state.zoom_level,
            )
            .max(1)
        } else {
            1
        };

        let (vis_start, vis_end, prio_end) = if bottom_row > top_row || (bottom_row == top_row && is_grid) {
            let start = (top_row * cols).min(total_vis);
            let end = ((bottom_row + 1) * cols).min(total_vis);
            let p_end = (end + lookahead_items.max(cols * 4)).min(total_vis);
            (start, end, p_end)
        } else {
            let initial = total_vis.min(120);
            (0, initial.min(48), initial)
        };

        let visible_only: Vec<usize> = visible_rc[vis_start..vis_end].to_vec();
        let prioritized: Vec<usize> = visible_rc[vis_start..prio_end].to_vec();
        (visible_only, prioritized)
    }

    /// Load Windows Shell icons & thumbnails in parallel across the two-tier priority STA worker pool.
    ///
    /// Fast path architecture:
    /// 1. Phase A (sync, zero-syscall): resolve already-cached disk thumbnails and extension icons
    ///    from in-memory indexes (`disk_thumb_exists_fast` / `get_ext_icon_cached`) immediately.
    /// 2. Phase B (priority STA pool + async PNG writer): deduplicate missing extension icons,
    ///    decode images via thread-local in-process WIC (`extract_image_wic`) with EXIF fast path,
    ///    seed `RenderImage` directly into `BoundedImageCache` (skipping disk re-read/PNG decode),
    ///    and persist PNGs off-thread via `enqueue_async_png_write`.
    pub fn load_icons(&mut self, cx: &mut Context<Self>) {
        #[cfg(windows)]
        {
            use crate::platform::thumbnail_service::{
                StaThumbnailPool, ThumbnailService, ThumbnailSize,
            };
            use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
            use std::time::UNIX_EPOCH;

            static LAST_DISK_PRUNE_EPOCH: AtomicU64 = AtomicU64::new(0);

            let (show_thumbnails, enable_disk_cache, thumb_limit) = {
                let s = self.state.settings.read(cx);
                (
                    s.config.preferences.show_thumbnails,
                    s.config.experimental.enable_thumbnail_cache,
                    s.config.experimental.thumbnail_cache_size_limit.max(512) as usize,
                )
            };

            let icon_dir = icons_cache_dir();
            let win_w = f32::from(self.state.last_window_size.width).max(900.0);
            let is_dual = self.state.main_view.pane_type == crate::ui::views::main_view::PaneType::Dual;
            let pane_w = if is_dual { (win_w - 260.0) * 0.5 } else { win_w - 240.0 }.max(320.0);

            let main_items = &self.state.main_view.items;
            let primary_len = main_items.len();
            let (visible_main, mut high_prio_items) =
                Self::viewport_item_indices(&self.state.main_view, pane_w, 40);
            let mut visible_set: rustc_hash::FxHashSet<usize> =
                visible_main.into_iter().collect();

            if is_dual {
                let (sec_vis, sec_prio) =
                    Self::viewport_item_indices(&self.state.secondary_view, pane_w, 32);
                visible_set.extend(sec_vis.into_iter().map(|i| primary_len + i));
                high_prio_items.extend(sec_prio.into_iter().map(|i| primary_len + i));
            }

            let sec_items = &self.state.secondary_view.items;
            let item_at = |idx: usize| -> Option<&crate::domain::metadata::FileItem> {
                if idx < primary_len {
                    main_items.get(idx)
                } else if is_dual {
                    sec_items.get(idx - primary_len)
                } else {
                    None
                }
            };

            let thumbnail_service = self.state.thumbnail_service.clone();
            let icon_cache = self.state.icon_cache.clone();
            let render_icon_cache = self.state.render_icon_cache.clone();
            let icon_dir_index = self.state.icon_dir_index.clone();
            let in_flight = self.state.in_flight_thumbnails.clone();
            let cancel = self.state.nav_cancel_guard.token();
            let viewport_gen = self.state.viewport_thumb_gen.clone();
            let weak_entity = cx.weak_entity();
            let mut async_cx = cx.to_async();

            let pool = StaThumbnailPool::global();

            // Helper closure for computing ext key & whether per-extension icon cache applies.
            let classify_item = |path: &FilesPath, is_dir: bool| -> (String, String, bool) {
                let ext = path
                    .as_path()
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let use_ext_cache =
                    !is_dir && (!show_thumbnails || !is_thumbnail_eligible_ext(&ext));
                let ext_key = if ext.is_empty() {
                    "_noext".to_string()
                } else {
                    ext.clone()
                };
                (ext, ext_key, use_ext_cache)
            };

            // Phase A: Synchronous, zero-syscall resolution from in-memory indexes.
            let mut instant_hits: Vec<(FilesPath, std::path::PathBuf)> = Vec::new();
            let mut uncached_high_visible = false;

            // (path, is_dir, known_size, known_mtime, ext, ext_key, use_ext_cache, high_priority)
            type WorkEntry = (FilesPath, bool, u64, u64, String, String, bool, bool);
            let mut work_items: Vec<WorkEntry> = Vec::new();
            let mut dedup_ext_waiters: rustc_hash::FxHashMap<String, Vec<FilesPath>> =
                rustc_hash::FxHashMap::default();

            let mut queued_indices: rustc_hash::FxHashSet<usize> =
                rustc_hash::FxHashSet::default();

            {
                let cache_guard = icon_cache.lock().ok();
                let rc_guard = render_icon_cache.lock().ok();
                let mut flight_guard = in_flight.lock().ok();

                for idx in high_prio_items {
                    if !queued_indices.insert(idx) {
                        continue;
                    }
                    let Some(item) = item_at(idx) else {
                        continue;
                    };
                    if cache_guard.as_ref().is_some_and(|cg| cg.contains(&item.path))
                        || rc_guard.as_ref().is_some_and(|rc| rc.contains(&item.path))
                    {
                        continue;
                    }
                    let is_dir = matches!(
                        item.file_type,
                        crate::storage::storage::FileType::Directory
                    );
                    let mtime_secs = item
                        .modified
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map(|d| d.as_secs())
                        .unwrap_or(0);
                    let (ext, ext_key, use_ext_cache) = classify_item(&item.path, is_dir);

                    // Zero-syscall instant lookup for extension icons.
                    if use_ext_cache {
                        if let Some(ext_png) = crate::app_state::get_ext_icon_cached(&ext_key) {
                            instant_hits.push((item.path.clone(), ext_png));
                            continue;
                        }
                        let ext_filename = format!("_ext_{}.png", ext_key);
                        if enable_disk_cache
                            && crate::app_state::disk_thumb_exists_fast(&ext_filename)
                        {
                            let ext_png = icon_dir.join(ext_filename);
                            crate::app_state::put_ext_icon_cached(ext_key.clone(), ext_png.clone());
                            instant_hits.push((item.path.clone(), ext_png));
                            continue;
                        }
                    } else if enable_disk_cache && mtime_secs != 0 {
                        let disk_name = format!(
                            "{}.png",
                            crate::app_state::thumbnail_disk_cache_key(
                                &item.path, item.size, mtime_secs
                            )
                        );
                        if crate::app_state::disk_thumb_exists_fast(&disk_name) {
                            instant_hits.push((item.path.clone(), icon_dir.join(disk_name)));
                            continue;
                        }
                    }

                    if let Some(ref mut fg) = flight_guard
                        && !fg.insert(item.path.clone())
                    {
                        continue;
                    }
                    if visible_set.contains(&idx) {
                        uncached_high_visible = true;
                    }
                    if use_ext_cache {
                        dedup_ext_waiters
                            .entry(ext_key)
                            .or_default()
                            .push(item.path.clone());
                    } else {
                        work_items.push((
                            item.path.clone(),
                            is_dir,
                            item.size,
                            mtime_secs,
                            ext,
                            ext_key,
                            false,
                            true,
                        ));
                    }
                    if work_items.len() >= 96 {
                        break;
                    }
                }

                // Off-screen trickle-fill: only enqueue low-priority jobs when there are
                // no uncached visible items and no high-priority backlog on the pool.
                let total = if is_dual {
                    primary_len + sec_items.len()
                } else {
                    primary_len
                };
                if !uncached_high_visible
                    && !pool.has_high_priority_pending()
                    && total > 0
                    && work_items.len() < 32
                {
                    let start = TRICKLE_CURSOR.load(Ordering::Relaxed) % total;
                    let mut added = 0usize;
                    let mut scanned = 0usize;
                    while added < 32 && scanned < 4_096.min(total) {
                        let idx = (start + scanned) % total;
                        scanned += 1;
                        if queued_indices.contains(&idx) {
                            continue;
                        }
                        let Some(item) = item_at(idx) else {
                            continue;
                        };
                        if cache_guard.as_ref().is_some_and(|cg| cg.contains(&item.path))
                            || rc_guard.as_ref().is_some_and(|rc| rc.contains(&item.path))
                        {
                            continue;
                        }
                        let is_dir = matches!(
                            item.file_type,
                            crate::storage::storage::FileType::Directory
                        );
                        let mtime_secs = item
                            .modified
                            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                            .map(|d| d.as_secs())
                            .unwrap_or(0);
                        let (ext, ext_key, use_ext_cache) = classify_item(&item.path, is_dir);

                        if use_ext_cache {
                            if let Some(ext_png) = crate::app_state::get_ext_icon_cached(&ext_key) {
                                instant_hits.push((item.path.clone(), ext_png));
                                continue;
                            }
                            let ext_filename = format!("_ext_{}.png", ext_key);
                            if enable_disk_cache
                                && crate::app_state::disk_thumb_exists_fast(&ext_filename)
                            {
                                let ext_png = icon_dir.join(ext_filename);
                                crate::app_state::put_ext_icon_cached(
                                    ext_key.clone(),
                                    ext_png.clone(),
                                );
                                instant_hits.push((item.path.clone(), ext_png));
                                continue;
                            }
                        } else if enable_disk_cache && mtime_secs != 0 {
                            let disk_name = format!(
                                "{}.png",
                                crate::app_state::thumbnail_disk_cache_key(
                                    &item.path, item.size, mtime_secs
                                )
                            );
                            if crate::app_state::disk_thumb_exists_fast(&disk_name) {
                                instant_hits.push((item.path.clone(), icon_dir.join(disk_name)));
                                continue;
                            }
                        }

                        if let Some(ref mut fg) = flight_guard
                            && !fg.insert(item.path.clone())
                        {
                            continue;
                        }
                        if use_ext_cache {
                            dedup_ext_waiters
                                .entry(ext_key)
                                .or_default()
                                .push(item.path.clone());
                        } else {
                            work_items.push((
                                item.path.clone(),
                                is_dir,
                                item.size,
                                mtime_secs,
                                ext,
                                ext_key,
                                false,
                                false,
                            ));
                        }
                        added += 1;
                    }
                    TRICKLE_CURSOR.store(start + scanned, Ordering::Relaxed);
                }
            }

            // Apply all instant hits immediately without touching the STA pool.
            if !instant_hits.is_empty() {
                if let Ok(mut cg) = icon_cache.lock() {
                    let mut idx_guard = icon_dir_index.lock();
                    let main_dir = self.state.main_view.primary_path.as_path();
                    let sec_dir = self.state.secondary_view.primary_path.as_path();
                    for (path, png_path) in instant_hits {
                        crate::app_state::put_icon_cache_entry(
                            &mut cg,
                            &mut idx_guard,
                            path.clone(),
                            png_path.clone(),
                        );
                        let parent = path.as_path().parent();
                        if parent == Some(main_dir) {
                            self.state
                                .main_view
                                .icon_paths
                                .insert(path.clone(), png_path.clone());
                        }
                        if is_dual && parent == Some(sec_dir) {
                            self.state
                                .secondary_view
                                .icon_paths
                                .insert(path.clone(), png_path.clone());
                            self.state.main_view.icon_paths.insert(path, png_path);
                        }
                    }
                }
                cx.notify();
            }

            if work_items.is_empty() && dedup_ext_waiters.is_empty() {
                return;
            }

            // Bump viewport generation only when new uncached visible items are queued
            // so stale high-priority jobs from earlier scroll positions bail early.
            let my_gen = if uncached_high_visible {
                viewport_gen.fetch_add(1, AtomicOrdering::Relaxed) + 1
            } else {
                viewport_gen.load(AtomicOrdering::Relaxed)
            };

            // Periodically prune disk cache in background if over user limit (max once per 30s).
            if enable_disk_cache {
                let now_secs = std::time::SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let prev = LAST_DISK_PRUNE_EPOCH.load(AtomicOrdering::Relaxed);
                if now_secs.saturating_sub(prev) >= 30
                    && LAST_DISK_PRUNE_EPOCH
                        .compare_exchange(
                            prev,
                            now_secs,
                            AtomicOrdering::Relaxed,
                            AtomicOrdering::Relaxed,
                        )
                        .is_ok()
                {
                    std::thread::spawn(move || {
                        crate::app_state::prune_disk_thumbnail_cache(thumb_limit);
                    });
                }
            }

            // Phase B: Dispatch deduplicated extension icons & priority thumbnail jobs.
            type ThumbMsg = (
                FilesPath,
                Option<std::path::PathBuf>,
                Option<std::sync::Arc<gpui::RenderImage>>,
            );

            cx.foreground_executor()
                .spawn(async move {
                    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<ThumbMsg>();

                    // 1. Deduplicated extension icon jobs (one STA call per missing extension).
                    for (ext_key, waiting_paths) in dedup_ext_waiters {
                        let tx = tx.clone();
                        let svc = thumbnail_service.clone();
                        let dir = icon_dir.clone();
                        let c_tok = cancel.clone();
                        pool.spawn_priority(true, move || {
                            if c_tok.is_cancelled() {
                                for p in waiting_paths {
                                    let _ = tx.send((p, None, None));
                                }
                                return;
                            }
                            let ext_for_shell = if ext_key == "_noext" {
                                ""
                            } else {
                                ext_key.as_str()
                            };
                            let ext_png = dir.join(format!("_ext_{}.png", ext_key));
                            let mut render_img: Option<std::sync::Arc<gpui::RenderImage>> = None;
                            let resolved = if let Some(cached) =
                                crate::app_state::get_ext_icon_cached(&ext_key)
                            {
                                Some(cached)
                            } else if let Some(res) = svc.extract_shell_icon_by_extension(
                                ext_for_shell,
                                false,
                                ThumbnailSize::Large,
                            ) {
                                let built = if enable_disk_cache {
                                    let r = ThumbnailService::bgra_to_render_image(
                                        res.data.clone(),
                                        res.width,
                                        res.height,
                                    );
                                    if r.is_some() {
                                        let ext_key_cb = ext_key.clone();
                                        ThumbnailService::enqueue_async_png_write(
                                            std::sync::Arc::new(res.data),
                                            res.width,
                                            res.height,
                                            ext_png.clone(),
                                            Some(Box::new(move |written_path| {
                                                crate::app_state::put_ext_icon_cached(
                                                    ext_key_cb,
                                                    written_path.to_path_buf(),
                                                );
                                            })),
                                        );
                                    }
                                    r
                                } else {
                                    ThumbnailService::bgra_to_render_image(
                                        res.data, res.width, res.height,
                                    )
                                };
                                render_img = built;
                                None
                            } else {
                                None
                            };

                            for p in waiting_paths {
                                let _ = tx.send((p, resolved.clone(), render_img.clone()));
                            }
                        });
                    }

                    // 2. Per-item thumbnail / folder / image jobs.
                    for (path, is_dir, known_size, known_mtime, ext, _ext_key, _use_ext, high_prio) in
                        work_items
                    {
                        let tx = tx.clone();
                        let svc = thumbnail_service.clone();
                        let dir = icon_dir.clone();
                        let c_tok = cancel.clone();
                        let vp_gen = viewport_gen.clone();
                        let ic_bg = icon_cache.clone();
                        let idx_bg = icon_dir_index.clone();
                        pool.spawn_priority(high_prio, move || {
                            if c_tok.is_cancelled()
                                || (high_prio && vp_gen.load(AtomicOrdering::Relaxed) != my_gen)
                            {
                                let _ = tx.send((path, None, None));
                                return;
                            }

                            // Avoid redundant std::fs::metadata syscall when FileItem already has mtime.
                            let (fsize, mtime_secs, exists_on_disk) = if known_mtime != 0 || is_dir {
                                (known_size, known_mtime, true)
                            } else if let Ok(meta) = std::fs::metadata(path.as_path()) {
                                let mt = meta
                                    .modified()
                                    .ok()
                                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                                    .map(|d| d.as_secs())
                                    .unwrap_or(0);
                                (meta.len(), mt, true)
                            } else {
                                (known_size, 0, false)
                            };

                            if !exists_on_disk {
                                // Virtual item (e.g. inside an archive): resolve per-extension icon.
                                let ext_key = if is_dir {
                                    "__folder".to_string()
                                } else if ext.is_empty() {
                                    "_noext".to_string()
                                } else {
                                    ext.clone()
                                };
                                let ext_png = dir.join(format!("_ext_{}.png", ext_key));
                                if let Some(cached) = crate::app_state::get_ext_icon_cached(&ext_key)
                                {
                                    let _ = tx.send((path, Some(cached), None));
                                    return;
                                }
                                let ext_arg = if is_dir || ext_key == "_noext" {
                                    ""
                                } else {
                                    ext.as_str()
                                };
                                if let Some(res) = svc.extract_shell_icon_by_extension(
                                    ext_arg,
                                    is_dir,
                                    ThumbnailSize::Large,
                                ) {
                                    let r = if enable_disk_cache {
                                        let built = ThumbnailService::bgra_to_render_image(
                                            res.data.clone(),
                                            res.width,
                                            res.height,
                                        );
                                        if built.is_some() {
                                            let ext_key_cb = ext_key.clone();
                                            ThumbnailService::enqueue_async_png_write(
                                                std::sync::Arc::new(res.data),
                                                res.width,
                                                res.height,
                                                ext_png.clone(),
                                                Some(Box::new(move |written_path| {
                                                    crate::app_state::put_ext_icon_cached(
                                                        ext_key_cb,
                                                        written_path.to_path_buf(),
                                                    );
                                                })),
                                            );
                                        }
                                        built
                                    } else {
                                        ThumbnailService::bgra_to_render_image(
                                            res.data, res.width, res.height,
                                        )
                                    };
                                    if r.is_some() {
                                        let _ = tx.send((path, None, r));
                                        return;
                                    }
                                }
                                let _ = tx.send((path, None, None));
                                return;
                            }

                            let disk_name = format!(
                                "{}.png",
                                crate::app_state::thumbnail_disk_cache_key(
                                    &path, fsize, mtime_secs
                                )
                            );
                            let cache_path = dir.join(&disk_name);

                            if enable_disk_cache && crate::app_state::disk_thumb_exists_fast(&disk_name)
                            {
                                let _ = tx.send((path, Some(cache_path), None));
                                return;
                            }

                            // Single-pass extraction: fast in-process WIC for images, direct shell extraction otherwise.
                            let thumb_res =
                                if !is_dir && ThumbnailService::is_wic_fast_image_ext(&ext) {
                                    ThumbnailService::extract_image_wic(&path, ThumbnailSize::Large)
                                        .map(Ok)
                                        .unwrap_or_else(|| {
                                            svc.extract_thumbnail(&path, ThumbnailSize::Large)
                                        })
                                } else {
                                    svc.extract_thumbnail(&path, ThumbnailSize::Large)
                                };

                            let mut final_thumb = thumb_res.ok().and_then(|thumb| {
                                let render_img = ThumbnailService::bgra_to_render_image(
                                    thumb.data.clone(),
                                    thumb.width,
                                    thumb.height,
                                );
                                render_img.map(|ri| (thumb, ri))
                            });

                            // Folder safety fallback: if Shell extraction failed or produced a
                            // blank bitmap, always fall back to the default jumbo folder icon
                            // so folders never render empty.
                            if final_thumb.is_none() && is_dir {
                                final_thumb = svc
                                    .extract_shell_icon_by_extension(
                                        "",
                                        true,
                                        ThumbnailSize::Large,
                                    )
                                    .and_then(|thumb| {
                                        let ri = ThumbnailService::bgra_to_render_image(
                                            thumb.data.clone(),
                                            thumb.width,
                                            thumb.height,
                                        )?;
                                        Some((thumb, ri))
                                    });
                            }

                            if let Some((thumb, render_img)) = final_thumb {
                                // Only enqueue disk write; do NOT send cache_path to icon_paths
                                // before the PNG exists on disk (prevents ENOENT blank tiles).
                                if enable_disk_cache {
                                    let p_cb = path.clone();
                                    let ic_cb = ic_bg.clone();
                                    let idx_cb = idx_bg.clone();
                                    ThumbnailService::enqueue_async_png_write(
                                        std::sync::Arc::new(thumb.data),
                                        thumb.width,
                                        thumb.height,
                                        cache_path,
                                        Some(Box::new(move |written_path| {
                                            if let Ok(mut cg) = ic_cb.lock() {
                                                let mut idx_g = idx_cb.lock();
                                                crate::app_state::put_icon_cache_entry(
                                                    &mut cg,
                                                    &mut idx_g,
                                                    p_cb,
                                                    written_path.to_path_buf(),
                                                );
                                            }
                                        })),
                                    );
                                }
                                let _ = tx.send((path, None, Some(render_img)));
                                return;
                            }

                            let _ = tx.send((path, None, None));
                        });
                    }
                    drop(tx);

                    while let Some(first) = rx.recv().await {
                        let mut batch = vec![first];
                        while batch.len() < 16 {
                            match rx.try_recv() {
                                Ok(item) => batch.push(item),
                                Err(_) => break,
                            }
                        }
                        let mut inserted_items: Vec<(
                            FilesPath,
                            Option<std::path::PathBuf>,
                            Option<std::sync::Arc<gpui::RenderImage>>,
                        )> = Vec::new();
                        {
                            let mut fg = in_flight.lock().ok();
                            let mut cg = icon_cache.lock().ok();
                            let mut rc = render_icon_cache.lock().ok();
                            let mut idx_guard = icon_dir_index.lock();
                            for (path, maybe_png, render_img) in batch {
                                if let Some(ref mut fg) = fg {
                                    fg.remove(&path);
                                }
                                if let Some(ref png_path) = maybe_png
                                    && let Some(ref mut cg) = cg
                                {
                                    crate::app_state::put_icon_cache_entry(
                                        cg,
                                        &mut idx_guard,
                                        path.clone(),
                                        png_path.clone(),
                                    );
                                }
                                if let Some(ref ri) = render_img
                                    && let Some(ref mut rc) = rc
                                {
                                    rc.put(path.clone(), ri.clone());
                                }
                                if maybe_png.is_some() || render_img.is_some() {
                                    inserted_items.push((path, maybe_png, render_img));
                                }
                            }
                        }
                        if !inserted_items.is_empty() {
                            let _ = weak_entity.update(&mut async_cx, |this, cx| {
                                let main_dir = this.state.main_view.primary_path.as_path();
                                let is_dual = this.state.main_view.pane_type
                                    == crate::ui::views::main_view::PaneType::Dual;
                                let sec_dir = this.state.secondary_view.primary_path.as_path();
                                for (path, maybe_png, render_img) in inserted_items {
                                    let parent = path.as_path().parent();
                                    let in_main = parent == Some(main_dir);
                                    let in_sec = is_dual && parent == Some(sec_dir);
                                    if let Some(png_path) = maybe_png {
                                        if in_main {
                                            this.state
                                                .main_view
                                                .icon_paths
                                                .insert(path.clone(), png_path.clone());
                                        }
                                        if in_sec {
                                            this.state
                                                .secondary_view
                                                .icon_paths
                                                .insert(path.clone(), png_path.clone());
                                            this.state
                                                .main_view
                                                .icon_paths
                                                .insert(path.clone(), png_path);
                                        }
                                    }
                                    if let Some(ri) = render_img {
                                        if in_main {
                                            this.state
                                                .main_view
                                                .icon_render_images
                                                .insert(path.clone(), ri.clone());
                                        }
                                        if in_sec {
                                            this.state
                                                .secondary_view
                                                .icon_render_images
                                                .insert(path.clone(), ri.clone());
                                            this.state
                                                .main_view
                                                .icon_render_images
                                                .insert(path, ri);
                                        }
                                    }
                                }
                                cx.notify();
                            });
                        }
                    }
                })
                .detach();
        }
        #[cfg(not(windows))]
        {
            let _ = cx;
        }
    }

    /// Check if visible viewport items lack icons, and if so, trigger
    /// icon loading for them. Safe to call repeatedly — already-cached
    /// icons are skipped and Grid View row-to-item scaling is handled accurately.
    pub fn refresh_icons_for_viewport(&mut self, cx: &mut Context<Self>) {
        let win_w = f32::from(self.state.last_window_size.width).max(900.0);
        let is_dual = self.state.main_view.pane_type == crate::ui::views::main_view::PaneType::Dual;
        let pane_w = if is_dual { (win_w - 260.0) * 0.5 } else { win_w - 240.0 }.max(320.0);

        let (visible_indices, _) =
            Self::viewport_item_indices(&self.state.main_view, pane_w, 0);
        let items = &self.state.main_view.items;

        let mut needs_reload = visible_indices.iter().any(|&i| {
            items
                .get(i)
                .is_some_and(|it| !self.state.main_view.has_icon(&it.path))
        });

        if !needs_reload && is_dual {
            let (sec_visible, _) =
                Self::viewport_item_indices(&self.state.secondary_view, pane_w, 0);
            let sec_items = &self.state.secondary_view.items;
            needs_reload = sec_visible.iter().any(|&i| {
                sec_items
                    .get(i)
                    .is_some_and(|it| !self.state.secondary_view.has_icon(&it.path))
            });
        }

        // Fall back to a bounded scan of the trickle window so off-screen items still warm up.
        if !needs_reload {
            let total = items.len();
            let cache_cap = self
                .state
                .settings
                .read(cx)
                .config
                .experimental
                .thumbnail_cache_size_limit
                .max(512) as usize;
            if total > 0 && total <= cache_cap
                && let Ok(cache) = self.state.icon_cache.lock()
                && let Ok(rc) = self.state.render_icon_cache.lock()
            {
                let start = TRICKLE_CURSOR.load(Ordering::Relaxed) % total;
                needs_reload = (0..4_096.min(total)).any(|o| {
                    let idx = (start + o) % total;
                    items
                        .get(idx)
                        .is_some_and(|it| !cache.contains(&it.path) && !rc.contains(&it.path))
                });
            }
        }

        if needs_reload {
            self.load_icons(cx);
        }
    }

    pub fn add_selected_to_shelf(&mut self, cx: &mut Context<Self>) {
        let items = &self.state.main_view.items;
        let shelf_items = &mut self.state.main_view.shelf_items;
        for &idx in &self.state.main_view.selected_indices {
            if let Some(item) = items.get(idx) {
                // Avoid duplicates
                if !shelf_items.iter().any(|s| s.path == item.path) {
                    shelf_items.push(crate::ui::views::main_view::ShelfItem {
                        path: item.path.clone(),
                        name: item.name.clone(),
                        is_dir: matches!(
                            item.file_type,
                            crate::storage::storage::FileType::Directory
                        ),
                        size: item.size,
                    });
                }
            }
        }
        cx.notify();
    }

    pub fn clear_shelf(&mut self, cx: &mut Context<Self>) {
        self.state.main_view.shelf_items.clear();
        cx.notify();
    }

    pub fn remove_from_shelf(&mut self, path: FilesPath, cx: &mut Context<Self>) {
        self.state.main_view.shelf_items.retain(|i| i.path != path);
        cx.notify();
    }

    pub fn open_command_palette(&mut self, cx: &mut Context<Self>) {
        self.activate_omnibar_command_mode(cx);
    }

    pub fn new_window(&mut self, cx: &mut Context<Self>) {
        let progress_engine = self.state.progress_engine.clone();
        // Create a new database for the new window (shared same file)
        let db_path = dirs::data_local_dir()
            .unwrap_or_else(|| std::path::PathBuf::from("."))
            .join("Files-Rust")
            .join("files-rs.db");
        let db = Arc::new(
            crate::core::database::Database::new(db_path).unwrap_or_else(|_| {
                crate::core::database::Database::new(std::path::PathBuf::from(":memory:"))
                    .expect("Failed to create in-memory database")
            }),
        );
        let fi_res = cx.reserve_entity();
        let file_items = cx.insert_entity(fi_res, |_| {
            crate::ui::views::main_view::FileItems::default()
        });
        let app_state = AppState::new(
            self.state.main_view.primary_path.clone(),
            file_items,
            self.state.settings.clone(),
            self.state.localization.clone(),
            self.state.navigation.clone(),
            progress_engine.clone(),
            db,
            cx,
        );

        let (transparent_window, mica_enabled, mica_alt, backdrop_material) = {
            let s = self.state.settings.read(cx);
            let a = &s.config().appearance;
            (
                a.transparent_window,
                a.mica_enabled,
                a.mica_alt,
                a.backdrop_material.clone(),
            )
        };
        let window_background = if transparent_window {
            gpui::WindowBackgroundAppearance::Transparent
        } else if mica_enabled && mica_alt {
            gpui::WindowBackgroundAppearance::MicaAltBackdrop
        } else if mica_enabled {
            gpui::WindowBackgroundAppearance::MicaBackdrop
        } else if backdrop_material.eq_ignore_ascii_case("acrylic") {
            gpui::WindowBackgroundAppearance::Blurred
        } else {
            gpui::WindowBackgroundAppearance::Opaque
        };

        let options = gpui::WindowOptions {
            window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds {
                origin: Default::default(),
                size: gpui::size(gpui::Pixels::from(1280.0), gpui::Pixels::from(800.0)),
            })),
            titlebar: None,
            window_background,
            ..Default::default()
        };

        let open_task = cx.open_window(options, move |window, cx| {
            let rx = progress_engine.subscribe();
            cx.new(|cx| AppWindow::new(app_state, rx, window, cx))
        });
        cx.spawn(async move |_, _| {
            if let Err(e) = open_task.await {
                tracing::error!("Failed to open window: {:?}", e);
            }
        })
        .detach();
    }
    // ─────────────────────────────────────────────────────────────────────────
    // Hover-to-preview tooltip (delayed appearance for files)
    // ─────────────────────────────────────────────────────────────────────────

    const HOVER_TOOLTIP_DELAY_MS: u64 = 900;

    /// Start the hover timer for a file item. After HOVER_TOOLTIP_DELAY_MS,
    /// the tooltip appears. Calling again with a different index cancels the
    /// previous timer and restarts.
    pub fn start_hover_timer(
        &mut self,
        index: usize,
        position: gpui::Point<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) {
        // Don't start if in hover selection mode
        if matches!(
            self.state.main_view.selection_mode,
            crate::ui::views::main_view::SelectionMode::HoverSelect
        ) {
            return;
        }

        // Don't start if a dialog/menu is open on top of the main view
        if self.state.active_dialog.is_some() {
            return;
        }

        // Validate item exists and is a file (not directory)
        {
            let Some(item) = self.state.main_view.items.get(index) else {
                return;
            };
            if matches!(item.file_type, FileType::Directory) {
                return;
            }
            // Already tracking this exact item - skip
            if self.hover_item_index == Some(index) {
                return;
            }
        }

        // Cancel any previous hover timer — assignment drops the old task
        self.hover_timer_task = None;

        // Store tracking state immediately
        self.hover_item_index = Some(index);

        let target_index = index;
        let tooltip_pos = position;
        let mut async_app = cx.to_async();

        let task = cx.spawn(
            move |this_weak: WeakEntity<Self>, _: &mut AsyncApp| async move {
                // Wait for hover delay on background
                async_app
                    .background_executor()
                    .timer(std::time::Duration::from_millis(
                        Self::HOVER_TOOLTIP_DELAY_MS,
                    ))
                    .await;

                // Check if we're still hovering the same item
                let still_hovering = this_weak
                    .update(&mut async_app, |this, _cx| {
                        this.hover_item_index == Some(target_index)
                    })
                    .unwrap_or(false);

                if still_hovering {
                    // Show file preview tooltip
                    this_weak
                        .update(&mut async_app, |this, cx| {
                            if let Some(item) = this.state.main_view.items.get(target_index) {
                                this.hover_tooltip = Some(HoverTooltipData {
                                    position: tooltip_pos,
                                    item: item.clone(),
                                });
                                cx.notify();
                            }
                        })
                        .ok();
                }
            },
        );

        self.hover_timer_task = Some(task);
    }

    /// Stop the hover timer and clear the tooltip.
    pub fn stop_hover_timer(&mut self, cx: &mut Context<Self>) {
        // Drop the old task to cancel it
        self.hover_timer_task = None;
        self.hover_item_index = None;
        self.hover_tooltip = None;
        cx.notify();
    }

    const BUTTON_TOOLTIP_DELAY_MS: u64 = 1250;

    /// Start hover timer for button/command tooltip.
    pub fn start_button_tooltip(
        &mut self,
        text: String,
        shortcut: Option<String>,
        position: gpui::Point<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) {
        if !self.state.settings.read(cx).config.preferences.show_button_tooltips {
            return;
        }

        if let Some(tip) = &self.button_tooltip
            && tip.text == text {
                return;
            }

        self.button_tooltip_task = None;

        let mut async_app = cx.to_async();
        let task = cx.spawn(
            move |this_weak: WeakEntity<Self>, _: &mut AsyncApp| async move {
                async_app
                    .background_executor()
                    .timer(std::time::Duration::from_millis(Self::BUTTON_TOOLTIP_DELAY_MS))
                    .await;

                this_weak
                    .update(&mut async_app, |this, cx| {
                        this.button_tooltip = Some(ButtonTooltipData {
                            text,
                            shortcut,
                            position,
                        });
                        cx.notify();
                    })
                    .ok();
            },
        );

        self.button_tooltip_task = Some(task);
    }

    /// Clear button tooltip and cancel pending timer.
    pub fn stop_button_tooltip(&mut self, cx: &mut Context<Self>) {
        if self.button_tooltip.is_some() || self.button_tooltip_task.is_some() {
            self.button_tooltip_task = None;
            self.button_tooltip = None;
            cx.notify();
        }
    }

    /// Schedule a rich sidebar item tooltip after a 250 ms hover delay.
    pub fn start_sidebar_tooltip(&mut self, data: SidebarTooltipData, cx: &mut Context<Self>) {
        self.sidebar_tooltip_key = Some(data.title.clone());
        self.sidebar_tooltip_task = None;
        if self.sidebar_tooltip.take().is_some() {
            cx.notify();
        }

        let expected_key = data.title.clone();
        let mut async_app = cx.to_async();
        let task = cx.spawn(
            move |this_weak: WeakEntity<Self>, _: &mut AsyncApp| async move {
                async_app
                    .background_executor()
                    .timer(std::time::Duration::from_millis(250))
                    .await;

                this_weak
                    .update(&mut async_app, |this, cx| {
                        if this.sidebar_tooltip_key.as_deref() == Some(expected_key.as_str()) {
                            this.sidebar_tooltip = Some(data);
                            cx.notify();
                        }
                    })
                    .ok();
            },
        );

        self.sidebar_tooltip_task = Some(task);
    }

    /// Clear sidebar tooltip and cancel any pending hover timer.
    pub fn stop_sidebar_tooltip(&mut self, cx: &mut Context<Self>) {
        self.sidebar_tooltip_key = None;
        self.sidebar_tooltip_task = None;
        if self.sidebar_tooltip.take().is_some() {
            cx.notify();
        }
    }

    /// Clear sidebar tooltip only if `key` is still the active hovered item.
    pub fn stop_sidebar_tooltip_if_key(&mut self, key: &str, cx: &mut Context<Self>) {
        if self.sidebar_tooltip_key.as_deref() == Some(key) {
            self.stop_sidebar_tooltip(cx);
        }
    }

    /// Returns true if the action was handled.
    pub fn dispatch_action(
        &mut self,
        action: crate::core::action_registry::ActionKind,
        cx: &mut Context<Self>,
    ) -> bool {
        use crate::config::config::{GroupColumn, SortBy, ViewMode};
        use crate::core::action_registry::ActionKind;

        if let Some(btn_id) = match action {
            ActionKind::NavigateBack => Some("nav-back"),
            ActionKind::NavigateForward => Some("nav-forward"),
            ActionKind::NavigateUp => Some("nav-up"),
            ActionKind::Refresh => Some("nav-refresh"),
            ActionKind::NewFolder | ActionKind::NewFile => Some("tb-new"),
            ActionKind::Cut => Some("tb-cut"),
            ActionKind::Copy => Some("tb-copy"),
            ActionKind::Paste => Some("tb-paste"),
            ActionKind::Rename => Some("tb-rename"),
            ActionKind::Delete | ActionKind::PermanentDelete => Some("tb-delete"),
            ActionKind::OpenProperties => Some("tb-props"),
            ActionKind::TogglePreviewPane
            | ActionKind::ToggleDetailsPane
            | ActionKind::ToggleInfoPane => Some("tb-pane"),
            _ => None,
        } {
            self.highlight_button_with_expiry(btn_id, cx);
            cx.notify();
        }

        match action {
            ActionKind::NavigateBack => self.navigate_back(cx),
            ActionKind::NavigateForward => self.navigate_forward(cx),
            ActionKind::NavigateUp => self.navigate_up(cx),
            ActionKind::NavigateToRoot => self.navigate_to_root(cx),
            ActionKind::NavigateHome => self.navigate(FilesPath::new("Home"), cx),
            ActionKind::EditPath | ActionKind::FocusPathBar => {
                self.activate_omnibar_path_mode(cx);
            }
            ActionKind::SelectAll => self.select_all(cx),
            ActionKind::InvertSelection => self.invert_selection(cx),
            ActionKind::Copy => self.copy_selected(cx),
            ActionKind::Cut => self.cut_selected(cx),
            ActionKind::Paste => self.paste(cx),
            ActionKind::PasteAsShortcut => self.paste_as_shortcut(cx),
            ActionKind::CopyItemPath => self.copy_item_path(cx),
            ActionKind::CopyItemPathWithQuotes => {
                let active_view = self.state.active_view();
                let mut indices: Vec<usize> = active_view.selected_indices.iter().copied().collect();
                indices.sort_unstable();
                let paths: Vec<String> = indices
                    .into_iter()
                    .filter_map(|idx| active_view.items.get(idx))
                    .map(|item| format!("\"{}\"", item.path.to_string_lossy()))
                    .collect();
                let count = paths.len();
                let text = if paths.is_empty() {
                    format!("\"{}\"", active_view.primary_path.to_string_lossy())
                } else {
                    #[cfg(windows)]
                    let sep = "\r\n";
                    #[cfg(not(windows))]
                    let sep = "\n";
                    paths.join(sep)
                };
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                self.push_toast(
                    if count > 1 {
                        format!("Copied {} quoted paths", count)
                    } else {
                        "Copied quoted path".to_string()
                    },
                    crate::ui::components::status_center::ToastSeverity::Info,
                    cx,
                );
            }
            ActionKind::NewFolder => self.new_folder(cx),
            ActionKind::NewFile => self.new_file(cx),
            ActionKind::CreateShortcut => self.paste_as_shortcut(cx),
            ActionKind::CreateFolderWithSelection => self.create_folder_with_selection(cx),
            ActionKind::DuplicateItem => {
                let active_view = self.state.active_view();
                let dest_dir = active_view.primary_path.as_path().to_path_buf();
                let sources: Vec<std::path::PathBuf> = active_view
                    .selected_indices
                    .iter()
                    .filter_map(|&idx| active_view.items.get(idx))
                    .map(|item| item.path.as_path().to_path_buf())
                    .collect();
                if !sources.is_empty() && dest_dir.is_dir() {
                    let progress_engine = self.state.progress_engine.clone();
                    let this_weak = cx.weak_entity();
                    let mut async_cx = cx.to_async();
                    let total = sources.len();
                    cx.foreground_executor()
                        .spawn(async move {
                            use crate::core::progress::OpKind;
                            use crate::core::transfer::{
                                run_copy_job_recorded_rt, TransferOutcome,
                            };
                            use crate::core::undo_redo::CopyFilesAction;
                            let job_id = progress_engine
                                .start_job(format!("Duplicate ({} items)", total), OpKind::Copy)
                                .await;
                            let (outcome, pairs) = run_copy_job_recorded_rt(
                                progress_engine.clone(),
                                job_id,
                                sources,
                                dest_dir,
                            )
                            .await;
                            match outcome {
                                TransferOutcome::Done => progress_engine.complete_job(job_id).await,
                                TransferOutcome::Cancelled => {}
                                TransferOutcome::Failed(reason) => {
                                    progress_engine.fail_job(job_id, reason).await
                                }
                            }
                            let _ = this_weak.update(&mut async_cx, |this, cx| {
                                if !pairs.is_empty() {
                                    this.state
                                        .undo_redo
                                        .record_executed(Box::new(CopyFilesAction { pairs }));
                                }
                                this.refresh(cx);
                            });
                        })
                        .detach();
                }
            }
            ActionKind::OpenSelectedItem | ActionKind::OpenItem => {
                let pane_focus = self.state.active_pane_focus();
                if let Some(&idx) = self.state.pane_view(pane_focus).selected_indices.iter().next() {
                    self.open_item_in_pane(pane_focus, idx, cx);
                }
            }
            ActionKind::OpenInNewTab | ActionKind::MiddleClickOpenNewTab => {
                let pane_focus = self.state.active_pane_focus();
                if let Some(&idx) = self.state.pane_view(pane_focus).selected_indices.iter().next()
                    && let Some(item) = self.state.pane_view(pane_focus).items.get(idx).cloned()
                        && matches!(item.file_type, FileType::Directory) {
                            self.open_in_new_tab(item.path, cx);
                        }
            }
            ActionKind::OpenInNewWindow => {
                let pane_focus = self.state.active_pane_focus();
                if let Some(&idx) = self.state.pane_view(pane_focus).selected_indices.iter().next()
                    && let Some(item) = self.state.pane_view(pane_focus).items.get(idx).cloned() {
                        self.open_in_new_window(item.path, cx);
                    }
            }
            ActionKind::OpenInNewPane => {
                let pane_focus = self.state.active_pane_focus();
                if let Some(&idx) = self.state.pane_view(pane_focus).selected_indices.iter().next()
                    && let Some(item) = self.state.pane_view(pane_focus).items.get(idx).cloned()
                        && matches!(item.file_type, FileType::Directory) {
                            self.open_in_secondary_pane(item.path, cx);
                        }
            }
            ActionKind::ShareItem => self.share_selected(cx),
            ActionKind::PinToStart => {
                let path = self
                    .state
                    .active_view()
                    .selected_indices
                    .iter()
                    .next()
                    .and_then(|&idx| self.state.active_view().items.get(idx))
                    .map(|it| it.path.clone())
                    .unwrap_or_else(|| self.state.active_view().primary_path.clone());
                self.pin_folder(path, cx);
            }
            ActionKind::UnpinFromStart => {
                let path = self
                    .state
                    .active_view()
                    .selected_indices
                    .iter()
                    .next()
                    .and_then(|&idx| self.state.active_view().items.get(idx))
                    .map(|it| it.path.clone())
                    .unwrap_or_else(|| self.state.active_view().primary_path.clone());
                self.unpin_folder(path, cx);
            }
            ActionKind::Rename => {
                if let Some(&idx) = self.state.active_view().selected_indices.iter().next() {
                    self.start_rename(idx, cx);
                }
            }
            ActionKind::Delete => {
                if matches!(
                    self.state.active_view().target,
                    crate::ui::views::main_view::ViewTarget::RecycleBin
                ) {
                    self.delete_selected_recycle_bin(cx);
                } else {
                    self.delete_selected(cx);
                }
            }
            ActionKind::PermanentDelete => {
                if matches!(
                    self.state.active_view().target,
                    crate::ui::views::main_view::ViewTarget::RecycleBin
                ) {
                    self.delete_selected_recycle_bin(cx);
                } else {
                    self.delete_permanently(cx);
                }
            }
            ActionKind::EmptyRecycleBin => self.empty_recycle_bin(cx),
            ActionKind::RestoreRecycleBin => self.restore_selected_recycle_bin(cx),
            ActionKind::RestoreAllRecycleBin => self.restore_all_recycle_bin(cx),
            ActionKind::ExtractArchive
            | ActionKind::ExtractHere
            | ActionKind::ExtractToFolder
            | ActionKind::ExtractArchiveHere => {
                self.extract_selected_archive(cx);
            }
            ActionKind::CompressToZip
            | ActionKind::CompressTo7z
            | ActionKind::CompressToTar
            | ActionKind::CreateArchive => {
                self.compress_selected_items(cx);
            }
            ActionKind::RotateImageLeft | ActionKind::RotateImageRight => {
                let dir = if action == ActionKind::RotateImageLeft {
                    crate::core::image_service::RotationDirection::Left
                } else {
                    crate::core::image_service::RotationDirection::Right
                };
                let active_view = self.state.active_view();
                let paths: Vec<FilesPath> = active_view
                    .selected_indices
                    .iter()
                    .filter_map(|&idx| active_view.items.get(idx))
                    .map(|it| it.path.clone())
                    .collect();
                if !paths.is_empty() {
                    let this_weak = cx.weak_entity();
                    let mut async_cx = cx.to_async();
                    let icon_cache = self.state.icon_cache.clone();
                    let icon_dir_index = self.state.icon_dir_index.clone();
                    cx.foreground_executor()
                        .spawn(async move {
                            let (ok_cnt, err_msg) = async_cx
                                .background_executor()
                                .spawn(async move {
                                    let svc = crate::core::image_service::ImageService::new();
                                    let mut ok = 0usize;
                                    let mut last_err = None;
                                    for p in &paths {
                                        match svc.rotate_image(p, dir) {
                                            Ok(_) => {
                                                ok += 1;
                                                if let Ok(mut c) = icon_cache.lock() {
                                                    let mut idx = icon_dir_index.lock();
                                                    crate::app_state::pop_icon_cache_entry(
                                                        &mut c, &mut idx, p,
                                                    );
                                                }
                                            }
                                            Err(e) => last_err = Some(e.to_string()),
                                        }
                                    }
                                    (ok, last_err)
                                })
                                .await;
                            let _ = this_weak.update(&mut async_cx, |this, cx| {
                                if ok_cnt > 0 {
                                    this.refresh(cx);
                                    this.push_toast(
                                        format!("Rotated {} image(s)", ok_cnt),
                                        crate::ui::components::status_center::ToastSeverity::Info,
                                        cx,
                                    );
                                } else if let Some(err) = err_msg {
                                    this.push_toast(
                                        format!("Rotation failed: {}", err),
                                        crate::ui::components::status_center::ToastSeverity::Warning,
                                        cx,
                                    );
                                }
                            });
                        })
                        .detach();
                }
            }
            ActionKind::SetAsWallpaper | ActionKind::SetAsLockScreen => {
                let is_lock = action == ActionKind::SetAsLockScreen;
                let selected_path = {
                    let av = self.state.active_view();
                    av.selected_indices
                        .iter()
                        .next()
                        .and_then(|&idx| av.items.get(idx))
                        .map(|it| it.path.as_path().to_path_buf())
                };
                if let Some(target_path) = selected_path {
                    let this_weak = cx.weak_entity();
                    let mut async_cx = cx.to_async();
                    cx.foreground_executor()
                        .spawn(async move {
                            let res = async_cx
                                .background_executor()
                                .spawn(async move {
                                    let svc =
                                        crate::platform::wallpaper_service::WallpaperService::new();
                                    if is_lock {
                                        svc.set_as_lockscreen(&target_path).await
                                    } else {
                                        svc.set_as_wallpaper(&target_path).await
                                    }
                                })
                                .await;
                            let _ = this_weak.update(&mut async_cx, |this, cx| {
                                match res {
                                    Ok(r) if r.success => {
                                        this.push_toast(
                                            if is_lock {
                                                "Updated lock screen image.".to_string()
                                            } else {
                                                "Updated desktop wallpaper from selection.".to_string()
                                            },
                                            crate::ui::components::status_center::ToastSeverity::Success,
                                            cx,
                                        );
                                    }
                                    Ok(_) => {
                                        this.push_toast(
                                            "Background update not supported on this platform.".to_string(),
                                            crate::ui::components::status_center::ToastSeverity::Warning,
                                            cx,
                                        );
                                    }
                                    Err(e) => {
                                        this.push_toast(
                                            format!("Could not update background: {}", e),
                                            crate::ui::components::status_center::ToastSeverity::Warning,
                                            cx,
                                        );
                                    }
                                }
                            });
                        })
                        .detach();
                }
            }
            ActionKind::RunAsAdmin => {
                let pane_focus = self.state.active_pane_focus();
                if let Some(target_path) = self
                    .state
                    .pane_view(pane_focus)
                    .selected_indices
                    .iter()
                    .next()
                    .and_then(|&idx| self.state.pane_view(pane_focus).items.get(idx))
                    .map(|it| it.path.as_path().to_path_buf())
                {
                    #[cfg(windows)]
                    {
                        let weak = cx.weak_entity();
                        let mut async_cx = cx.to_async();
                        let target_path = dunce::simplified(&target_path).to_path_buf();
                        let bg = cx.background_executor().spawn(async move {
                            use std::os::windows::ffi::OsStrExt;
                            use windows::core::{w, PCWSTR};
                            use windows::Win32::UI::Shell::ShellExecuteW;
                            use windows::Win32::UI::WindowsAndMessaging::SW_SHOW;

                            let _com = crate::platform::windows_interop::ComGuard::sta();
                            let wide_file: Vec<u16> = target_path
                                .as_os_str()
                                .encode_wide()
                                .chain(std::iter::once(0))
                                .collect();
                            let dir_wide: Option<Vec<u16>> =
                                crate::platform::shell::resolve_launch_working_dir(&target_path)
                                    .map(|p| {
                                        p.as_os_str()
                                            .encode_wide()
                                            .chain(std::iter::once(0))
                                            .collect()
                                    });
                            let res = unsafe {
                                ShellExecuteW(
                                    None,
                                    w!("runas"),
                                    PCWSTR(wide_file.as_ptr()),
                                    PCWSTR::null(),
                                    dir_wide
                                        .as_ref()
                                        .map(|d| PCWSTR(d.as_ptr()))
                                        .unwrap_or(PCWSTR::null()),
                                    SW_SHOW,
                                )
                            };
                            res.0 as isize
                        });
                        cx.foreground_executor()
                            .spawn(async move {
                                let code = bg.await;
                                if code <= 32 {
                                    let _ = weak.update(&mut async_cx, |this, cx| {
                                        this.push_toast(
                                            format!("Could not elevate: ShellExecuteW error {}", code),
                                            crate::ui::components::status_center::ToastSeverity::Warning,
                                            cx,
                                        );
                                    });
                                }
                            })
                            .detach();
                    }
                    #[cfg(not(windows))]
                    {
                        let _ = target_path;
                        self.push_toast(
                            "Run as administrator is only supported on Windows".to_string(),
                            crate::ui::components::status_center::ToastSeverity::Warning,
                            cx,
                        );
                    }
                }
            }
            ActionKind::OpenProperties => self.open_properties_for_selected(cx),
            ActionKind::ToggleItemSelection => {
                let pane_focus = self.state.active_pane_focus();
                let cur = self
                    .state
                    .pane_view(pane_focus)
                    .last_clicked_index
                    .unwrap_or(0);
                if cur < self.state.pane_view(pane_focus).items.len() {
                    self.select_item_in_pane(pane_focus, cur, false, true, cx);
                }
            }
            ActionKind::ClearSelection => {
                if self.state.main_view.show_peek_modal {
                    self.close_peek_modal(cx);
                } else if self.state.show_shortcut_overlay {
                    self.state.show_shortcut_overlay = false;
                    cx.notify();
                } else if self.state.splash_state.visible {
                    self.dismiss_splash(cx);
                } else if self.state.main_view.search_state.is_searching
                    || !self.state.main_view.filter_text.is_empty()
                    || matches!(
                        self.state.nav_bar.omnibar_mode,
                        crate::ui::components::navigation_bar::OmnibarMode::Search
                    )
                {
                    self.clear_search(cx);
                } else if !self.state.active_view().selected_indices.is_empty() {
                    self.clear_selection(cx);
                }
            }
            ActionKind::Undo => self.undo(cx),
            ActionKind::Redo => self.redo(cx),
            ActionKind::Refresh => self.refresh(cx),
            ActionKind::Search | ActionKind::FindInPage => {
                self.activate_omnibar_search_mode(cx);
            }
            ActionKind::FilterItems => {
                self.state.main_view.show_filter_bar = !self.state.main_view.show_filter_bar;
                cx.notify();
            }
            ActionKind::ClearFilter => {
                if self.state.main_view.search_state.is_searching {
                    self.clear_search(cx);
                } else if !self.state.main_view.filter_text.is_empty() {
                    self.set_filter_text(String::new(), cx);
                }
            }
            ActionKind::ToggleHiddenFiles => self.toggle_setting("show_hidden_files", cx),
            ActionKind::ToggleDotFiles => self.toggle_setting("show_dot_files", cx),
            ActionKind::ToggleFileExtensions => self.toggle_setting("show_file_extensions", cx),
            ActionKind::ToggleDetailsPane => self.toggle_details_pane(cx),
            ActionKind::TogglePreviewPane => self.toggle_preview_pane(cx),
            ActionKind::ToggleInfoPane => self.toggle_info_pane(cx),
            ActionKind::ToggleSidebar => {
                self.state.sidebar_visible = !self.state.sidebar_visible;
                self.sync_sidebar_config(cx);
                cx.notify();
            }
            ActionKind::ToggleShelfPane => self.toggle_shelf_pane(cx),
            ActionKind::ToggleFullScreen => {
                self.state.is_fullscreen = !self.state.is_fullscreen;
                self.state.pending_toggle_fullscreen = true;
                cx.notify();
            }
            ActionKind::ToggleCompactOverlay => {
                if self.state.compact_overlay.is_active {
                    self.exit_compact_overlay(cx);
                } else {
                    self.enter_compact_overlay(cx);
                }
            }
            ActionKind::OpenPreviewPane => self.toggle_peek_modal(cx),
            ActionKind::ViewDetails => self.set_view_mode(ViewMode::Details, cx),
            ActionKind::ViewList => self.set_view_mode(ViewMode::List, cx),
            ActionKind::ViewGrid => self.set_view_mode(ViewMode::Grid, cx),
            ActionKind::ViewColumns => self.set_view_mode(ViewMode::Columns, cx),
            ActionKind::ViewTree => self.set_view_mode(ViewMode::Tree, cx),
            ActionKind::CycleViewMode => self.cycle_view_mode(cx),
            ActionKind::ZoomIn | ActionKind::MouseWheelZoomIn => {
                let z = (self.state.active_view().zoom_level + 0.1).min(1.0);
                self.set_zoom_level(z, cx);
            }
            ActionKind::ZoomOut | ActionKind::MouseWheelZoomOut => {
                let z = (self.state.active_view().zoom_level - 0.1).max(0.0);
                self.set_zoom_level(z, cx);
            }
            ActionKind::ZoomReset => {
                self.reset_zoom(cx);
            }
            ActionKind::SortByName => self.set_sort_column(SortBy::Name, cx),
            ActionKind::SortByDateModified => self.set_sort_column(SortBy::DateModified, cx),
            ActionKind::SortBySize => self.set_sort_column(SortBy::Size, cx),
            ActionKind::SortByType => self.set_sort_column(SortBy::Type, cx),
            ActionKind::ToggleSortDirection => {
                let asc = !self.state.active_view().sort.ascending;
                self.set_sort_ascending(asc, cx);
            }
            ActionKind::CycleGroupBy => self.cycle_group_by(cx),
            ActionKind::GroupByNone => self.set_group_by(GroupColumn::None, cx),
            ActionKind::CommandPalette => self.activate_omnibar_command_mode(cx),
            ActionKind::OpenTerminal => self.open_terminal_at_current(cx),
            ActionKind::OpenTerminalAsAdmin => {
                let path = self.state.active_view().primary_path.clone();
                self.open_terminal_as_admin(&path, cx);
            }
            ActionKind::OpenInIde | ActionKind::OpenInIDE => self.open_in_ide(None, cx),
            ActionKind::OpenStorageSense => {
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    let _ = std::process::Command::new("cmd")
                        .args(["/C", "start", "ms-settings:storagesense"])
                        .creation_flags(0x0800_0000)
                        .stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .spawn();
                }
            }
            ActionKind::NewTab => self.new_tab(cx),
            ActionKind::CloseTab | ActionKind::MiddleClickCloseTab => {
                let active = self.state.navigation.read(cx).tabs.active_tab_index;
                self.close_tab(active, cx);
            }
            ActionKind::CloseOtherTabs => {
                let active = self.state.navigation.read(cx).tabs.active_tab_index;
                self.close_other_tabs(active, cx);
            }
            ActionKind::CloseTabsToLeft => {
                let active = self.state.navigation.read(cx).tabs.active_tab_index;
                self.close_tabs_to_left(active, cx);
            }
            ActionKind::CloseTabsToRight => {
                let active = self.state.navigation.read(cx).tabs.active_tab_index;
                self.close_tabs_to_right(active, cx);
            }
            ActionKind::ReopenClosedTab => self.reopen_closed_tab(cx),
            ActionKind::DuplicateTab => {
                let active = self.state.navigation.read(cx).tabs.active_tab_index;
                self.duplicate_tab(active, cx);
            }
            ActionKind::PinTab => {
                let active = self.state.navigation.read(cx).tabs.active_tab_index;
                self.pin_tab(active, cx);
            }
            ActionKind::MoveTabLeft => self.move_active_tab_left(cx),
            ActionKind::MoveTabRight => self.move_active_tab_right(cx),
            ActionKind::MoveTabToNewWindow => {
                let active = self.state.navigation.read(cx).tabs.active_tab_index;
                self.move_tab_to_new_window(active, None, cx);
            }
            ActionKind::NewWindow => {
                let path = self.state.active_view().primary_path.clone();
                self.open_in_new_window(path, cx);
            }
            ActionKind::NextTab => self.cycle_tab_next(cx),
            ActionKind::PreviousTab => self.cycle_tab_prev(cx),
            ActionKind::SplitVertical => {
                self.state.navigation.update(cx, |nav, _cx| {
                    nav.split_pane_vertical();
                });
                let layout = self.state.navigation.read(cx).pane_layout;
                self.state.main_view.pane_type = match layout {
                    crate::core::navigation_manager::PaneLayout::Single => {
                        crate::ui::views::main_view::PaneType::Single
                    }
                    _ => crate::ui::views::main_view::PaneType::Dual,
                };
                if self.state.main_view.pane_type == crate::ui::views::main_view::PaneType::Dual {
                    self.state.main_view.dual_pane_split =
                        crate::ui::views::main_view::DualPaneSplit::Vertical;
                    self.sync_secondary_pane_on_split(cx);
                    self.focus_pane(crate::core::navigation_manager::PaneFocus::Secondary, cx);
                } else {
                    self.focus_pane(crate::core::navigation_manager::PaneFocus::Primary, cx);
                }
                cx.notify();
            }
            ActionKind::SplitHorizontal => {
                self.state.navigation.update(cx, |nav, _cx| {
                    nav.split_pane_horizontal();
                });
                let layout = self.state.navigation.read(cx).pane_layout;
                self.state.main_view.pane_type = match layout {
                    crate::core::navigation_manager::PaneLayout::Single => {
                        crate::ui::views::main_view::PaneType::Single
                    }
                    _ => crate::ui::views::main_view::PaneType::Dual,
                };
                if self.state.main_view.pane_type == crate::ui::views::main_view::PaneType::Dual {
                    self.state.main_view.dual_pane_split =
                        crate::ui::views::main_view::DualPaneSplit::Horizontal;
                    self.sync_secondary_pane_on_split(cx);
                    self.focus_pane(crate::core::navigation_manager::PaneFocus::Secondary, cx);
                } else {
                    self.focus_pane(crate::core::navigation_manager::PaneFocus::Primary, cx);
                }
                cx.notify();
            }
            ActionKind::CloseActivePane => {
                let active_pane = self.state.active_pane_focus();
                self.close_dual_pane(active_pane, cx);
            }
            ActionKind::SwitchPaneFocus => self.switch_pane_focus(cx),
            ActionKind::SwapPanes => {
                let p1 = self.state.main_view.primary_path.clone();
                let p2 = self.state.secondary_view.primary_path.clone();
                if !p2.to_string_lossy().is_empty() {
                    self.navigate_pane(p2, crate::core::navigation_manager::PaneFocus::Primary, cx);
                    self.navigate_pane(
                        p1,
                        crate::core::navigation_manager::PaneFocus::Secondary,
                        cx,
                    );
                }
            }
            ActionKind::OpenHelp => self.open_help(cx),
            ActionKind::OpenSettings => self.open_settings_tab(cx),
            ActionKind::ToggleCheckboxes => self.toggle_selection_checkboxes(cx),
            ActionKind::DualHorizontal | ActionKind::DualVertical => {
                let horizontal = action == ActionKind::DualHorizontal;
                self.state.navigation.update(cx, |nav, _cx| {
                    if horizontal {
                        nav.split_pane_horizontal();
                    } else {
                        nav.split_pane_vertical();
                    }
                });
                let layout = self.state.navigation.read(cx).pane_layout;
                self.state.main_view.pane_type = match layout {
                    crate::core::navigation_manager::PaneLayout::Single => {
                        crate::ui::views::main_view::PaneType::Single
                    }
                    _ => crate::ui::views::main_view::PaneType::Dual,
                };
                if self.state.main_view.pane_type
                    == crate::ui::views::main_view::PaneType::Dual
                {
                    self.sync_secondary_pane_on_split(cx);
                    self.focus_pane(crate::core::navigation_manager::PaneFocus::Secondary, cx);
                }
                cx.notify();
            }
            ActionKind::BulkRename => self.bulk_rename(cx),
            ActionKind::CycleSortColumn => self.cycle_sort_column(cx),
            ActionKind::CloseAllTabs => {
                self.state.navigation.update(cx, |nav, _cx| {
                    nav.tabs.close_all_tabs();
                });
                self.save_session(cx);
                self.sync_active_tab_to_views(cx);
                cx.notify();
            }
            ActionKind::ToggleDualPane => self.toggle_dual_pane(cx),
            ActionKind::ToggleToolbar => self.toggle_setting("show_toolbar", cx),
            ActionKind::MouseNavigateBack => self.navigate_back(cx),
            ActionKind::MouseNavigateForward => self.navigate_forward(cx),
            ActionKind::DoubleClickBlankGoUp => self.navigate_up(cx),
            ActionKind::RestoreLastSession => self.restore_last_session(cx),
        }
        true
    }

    /// Handle global mouse button combinations (Mouse4 Back, Mouse5 Forward, or custom ActionRegistry mouse combo).
    pub fn handle_mouse_button_combination(
        &mut self,
        button: gpui::MouseButton,
        modifiers: &gpui::Modifiers,
        cx: &mut Context<Self>,
    ) -> bool {
        // If Key & Mouse Combination Recorder is active, record this mouse button press!
        if self.state.settings_ui.recorder.is_some() {
            let combo =
                crate::core::action_registry::from_gpui_mouse_button(button, *modifiers, 1);
            self.record_candidate_binding(combo, cx);
            return true;
        }

        // Check custom ActionRegistry binding first
        {
            let combo =
                crate::core::action_registry::from_gpui_mouse_button(button, *modifiers, 1);
            if let Some(action) = self.state.action_registry.lookup(&combo) {
                return self.dispatch_action(action, cx);
            }
        }

        // Fallback to ActionsConfig mouse4_action / mouse5_action
        let (m4, m5) = {
            let cfg = &self.state.settings.read(cx).config.actions;
            (cfg.mouse4_action.clone(), cfg.mouse5_action.clone())
        };
        match button {
            gpui::MouseButton::Navigate(gpui::NavigationDirection::Back) => {
                match m4.as_str() {
                    "navigate_back" => self.navigate_back(cx),
                    "navigate_up" => self.navigate_up(cx),
                    _ => {}
                }
                true
            }
            gpui::MouseButton::Navigate(gpui::NavigationDirection::Forward) => {
                if m5 == "navigate_forward" {
                    self.navigate_forward(cx);
                }
                true
            }
            _ => false,
        }
    }

    /// Build the keyboard shortcut overlay modal.
    pub fn build_shortcut_overlay(&self, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui::*;
        let registry = &self.state.action_registry;
        let pairs = registry.iter();

        // Group actions by category
        let navigation: Vec<_> = pairs
            .iter()
            .filter(|(a, _)| {
                matches!(
                    a,
                    crate::core::action_registry::ActionKind::NavigateBack
                        | crate::core::action_registry::ActionKind::NavigateForward
                        | crate::core::action_registry::ActionKind::NavigateUp
                        | crate::core::action_registry::ActionKind::NavigateToRoot
                )
            })
            .cloned()
            .collect();

        let selection: Vec<_> = pairs
            .iter()
            .filter(|(a, _)| {
                matches!(
                    a,
                    crate::core::action_registry::ActionKind::SelectAll
                        | crate::core::action_registry::ActionKind::InvertSelection
                        | crate::core::action_registry::ActionKind::Copy
                        | crate::core::action_registry::ActionKind::Cut
                        | crate::core::action_registry::ActionKind::Paste
                        | crate::core::action_registry::ActionKind::Rename
                        | crate::core::action_registry::ActionKind::Delete
                        | crate::core::action_registry::ActionKind::PermanentDelete
                        | crate::core::action_registry::ActionKind::ClearSelection
                )
            })
            .cloned()
            .collect();

        let view_actions: Vec<_> = pairs
            .iter()
            .filter(|(a, _)| {
                matches!(
                    a,
                    crate::core::action_registry::ActionKind::Refresh
                        | crate::core::action_registry::ActionKind::Search
                        | crate::core::action_registry::ActionKind::ClearFilter
                        | crate::core::action_registry::ActionKind::ToggleHiddenFiles
                        | crate::core::action_registry::ActionKind::EditPath
                        | crate::core::action_registry::ActionKind::OpenPreviewPane
                )
            })
            .cloned()
            .collect();

        let tabs: Vec<_> = pairs
            .iter()
            .filter(|(a, _)| {
                matches!(
                    a,
                    crate::core::action_registry::ActionKind::NewTab
                        | crate::core::action_registry::ActionKind::CloseTab
                        | crate::core::action_registry::ActionKind::ReopenClosedTab
                        | crate::core::action_registry::ActionKind::NewWindow
                )
            })
            .cloned()
            .collect();

        let others: Vec<_> = pairs
            .iter()
            .filter(|(a, _)| matches!(a, crate::core::action_registry::ActionKind::CommandPalette))
            .cloned()
            .collect();

        let view = cx.entity().clone();

        div()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .right(px(0.0))
            .bottom(px(0.0))
            .bg(rgba(0x000000AAu32))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, {
                let view = view.clone();
                move |_, _, cx| {
                    view.update(cx, |this, cx| {
                        this.state.show_shortcut_overlay = false;
                        cx.notify();
                    });
                }
            })
            .child(
                div()
                    .bg(rgb(0x2D2D2Du32))
                    .rounded(px(12.0))
                    .p(px(24.0))
                    .w(px(560.0))
                    .h(px(440.0))
                    .on_mouse_down(MouseButton::Left, {
                        let _view = view.clone();
                        move |_, _, cx| {
                            // Clicking inside doesn't close
                            cx.stop_propagation();
                        }
                    })
                    .child(
                        div()
                            .flex_col()
                            .gap(px(16.0))
                            .h_full()
                            .overflow_hidden()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .font_weight(FontWeight(700.0))
                                            .text_size(px(18.0))
                                            .child("Keyboard Shortcuts"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .text_color(rgba(0xFFFFFF99u32))
                                            .child("Press Escape to close"),
                                    ),
                            )
                            .child(div().h(px(1.0)).w_full().bg(rgba(0xFFFFFF30u32)))
                            .child({
                                // Build sections as Vec to handle different types
                                let mut sections: Vec<AnyElement> = Vec::new();
                                if !navigation.is_empty() {
                                    sections.push(
                                        Self::shortcut_section("Navigation", &navigation)
                                            .into_any_element(),
                                    );
                                }
                                if !selection.is_empty() {
                                    sections.push(
                                        Self::shortcut_section("Selection & Editing", &selection)
                                            .into_any_element(),
                                    );
                                }
                                if !view_actions.is_empty() {
                                    sections.push(
                                        Self::shortcut_section("View", &view_actions)
                                            .into_any_element(),
                                    );
                                }
                                if !tabs.is_empty() {
                                    sections.push(
                                        Self::shortcut_section("Tabs & Windows", &tabs)
                                            .into_any_element(),
                                    );
                                }
                                if !others.is_empty() {
                                    sections.push(
                                        Self::shortcut_section("Commands", &others)
                                            .into_any_element(),
                                    );
                                }
                                div()
                                    .flex_col()
                                    .gap(px(12.0))
                                    .flex_grow(1.0)
                                    .overflow_hidden()
                                    .children(sections)
                            }),
                    ),
            )
    }

    pub(super) fn shortcut_section<'a>(
        title: &'a str,
        items: &'a [(
            crate::core::action_registry::ActionKind,
            crate::core::action_registry::KeyCombination,
        )],
    ) -> impl IntoElement + 'a {
        if items.is_empty() {
            return div().into_any_element();
        }
        div()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .font_weight(FontWeight(600.0))
                    .text_size(px(14.0))
                    .text_color(rgba(0xFFFFFFCCu32))
                    .child(title.to_string()),
            )
            .child(
                div()
                    .flex_col()
                    .gap(px(2.0))
                    .children(items.iter().map(|(action, key)| {
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .py(px(3.0))
                            .px(px(4.0))
                            .child(div().text_size(px(13.0)).child(action.label()))
                            .child(
                                div()
                                    .bg(rgba(0xFFFFFF30u32))
                                    .px(px(6.0))
                                    .py(px(2.0))
                                    .rounded(px(4.0))
                                    .text_size(px(12.0))
                                    .child(key.to_string()),
                            )
                    })),
            )
            .into_any_element()
    }

    /// Sync the File Picker `Folder:` / `File name:` text input from current selection.
    pub fn sync_picker_name_from_selection(&mut self) {
        let pane_focus = self.state.active_pane_focus();
        let view = match pane_focus {
            crate::core::navigation_manager::PaneFocus::Primary => &self.state.main_view,
            crate::core::navigation_manager::PaneFocus::Secondary => &self.state.secondary_view,
        };
        let selected: Vec<&crate::domain::metadata::FileItem> = view
            .selected_indices
            .iter()
            .filter_map(|&idx| view.items.get(idx))
            .collect();
        if let Some(ref mut picker) = self.state.picker {
            picker.sync_from_selection(&selected);
        }
    }

    /// Change the active file-type filter in File Picker mode and refresh the view.
    pub fn set_picker_filter(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(ref mut picker) = self.state.picker {
            if index < picker.config.filters.len() {
                picker.active_filter_index = index;
            }
            picker.filter_dropdown_open = false;
            let exts = picker.active_filter_extensions();
            self.state.main_view.picker_allowed_extensions = exts;
            self.state.main_view.bump_items_revision();
            cx.notify();
        }
    }

    /// Confirm the File Picker selection, record the chosen path(s), and close the picker.
    pub fn confirm_picker(&mut self, cx: &mut Context<Self>) {
        use crate::ui::components::file_picker::PickerResolveOutcome;
        let current_dir = self.state.main_view.primary_path.as_path().to_path_buf();
        let outcome = {
            let Some(ref picker) = self.state.picker else {
                return;
            };
            let pane_focus = self.state.active_pane_focus();
            let view = self.state.pane_view(pane_focus);
            let selected: Vec<&crate::domain::metadata::FileItem> = view
                .selected_indices
                .iter()
                .filter_map(|&idx| view.items.get(idx))
                .collect();
            picker.resolve_selection(&current_dir, &selected)
        };

        match outcome {
            PickerResolveOutcome::Confirmed(paths) => {
                if let Some(ref out_slot) = self.state.picker_result_out
                    && let Ok(mut guard) = out_slot.lock()
                {
                    *guard = Some(paths);
                }
                cx.quit();
            }
            PickerResolveOutcome::NavigateTo(dir_path) => {
                if let Some(ref mut picker) = self.state.picker {
                    if !matches!(
                        picker.config.mode,
                        crate::ui::components::file_picker::PickerMode::SaveFile
                    ) {
                        picker.name_input.set_text(String::new());
                    }
                    picker.validation_error = None;
                }
                let pane_focus = self.state.active_pane_focus();
                self.navigate_pane(
                    crate::core::path_util::FilesPath::new(&dir_path),
                    pane_focus,
                    cx,
                );
            }
            PickerResolveOutcome::Error(msg) => {
                if let Some(ref mut picker) = self.state.picker {
                    picker.validation_error = Some(msg);
                }
                cx.notify();
            }
        }
    }

    /// Cancel the File Picker dialog and exit with no selection.
    pub fn cancel_picker(&mut self, cx: &mut Context<Self>) {
        if let Some(ref out_slot) = self.state.picker_result_out
            && let Ok(mut guard) = out_slot.lock()
        {
            *guard = None;
        }
        cx.quit();
    }
}
