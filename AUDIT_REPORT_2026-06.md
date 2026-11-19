# Files-RS Codebase Audit & Rectification Report

> **Historical Note & Revision:** Originally written as the `2026-10-14` audit snapshot (`2026-06` filename preserved for link continuity); updated `2026-11-20` to reflect current architecture, bug fixes, and verified counts (`docs/specs/01_ARCHITECTURE_AUDIT.md` is the canonical live architectural spec).  
> **Scope:** Full codebase (`src/`, `examples/`, `Cargo.toml`, `.cargo/config.toml`, `scripts/`, `locales/`, docs, and comparison against bundled `Files-community` & `zed` references)  
> **Frontend Focus:** GPUI (`0.2.2`) cross-platform implementation (Slint deferred to future port)

---

## 1. Summary of Issues Rectified Directly in Code

### Critical Performance & Memory Fixes
1. **Eliminated $O(N^2)$ Phase 2 Metadata Enrichment Stall (`src/app_navigation.rs`)**
   - **Previous Bug:** Phase 2 iterated in 100-item chunks, performed a linear search `items.iter_mut().find(|i| i.path == path)` for every enriched file, and cloned `Vec<FileItem>` 500 times for 50,000 files.
   - **Fix Applied:** Indexed items as `Vec<(usize, FilesPath)>` in Phase 1, increased batch size to `2,048`, and updated items via `apply_enriched_batch_to_view` (direct `items.get_mut(idx)` fast path verified by path equality, with a lazy `HashMap` fallback if the user re-sorted mid-load).
2. **Wired `CancelGuard` into Navigation (`src/app_state.rs`, `src/app_navigation.rs`)**
   - **Previous Bug:** `CancelGuard` was never wired into `navigate()`, causing rapid folder clicks to race.
   - **Fix Applied:** Added `nav_cancel_guard` and `nav_cancel_guard_secondary` to `AppState` and wired cancellation tokens across all 4 navigation phases (`navigate`, `navigate_pane`, and Recycle Bin loads).
3. **Replaced $O(N)$ Per-File Git Discovery with Single-Pass Repository Scan (`src/domain/git_service.rs`, `src/app_navigation.rs`)**
   - **Fix Applied:** `GitService::get_directory_statuses(&dir_path)` opens the repository once and runs `repo.statuses(Some(&mut opts))` in a single pass.
4. **Bounded All In-Memory & Disk Thumbnail Caches (`src/platform/windows/thumbnail_service.rs`, `src/domain/thumbnail_cache.rs`, `src/app_state.rs`, `src/app.rs`)**
   - **Fix Applied:** Capped `ThumbnailService` at `MAX_RAW_BITMAP_CACHE_ENTRIES = 128` (`<= 32 MB`), `ThumbnailCache` at `MAX_CACHE_SIZE = 4_096`, `AppState::icon_cache` at `MAX_ICON_CACHE_ENTRIES = 8_192`, `tab_thumbnail_cache` at `256` entries, and `bounded_image_cache` with LRU eviction prior to resize + completed-load handling.
5. **Windowed Virtualization Across All Flat & Grouped Views (`src/ui/views/`)**
   - **Fix Applied:** Flat views (`Details`, `List`, `Cards`, `Grid`, `Columns`, `Tree`) use `uniform_list`, while variable-height grouped views use `GroupedItemType` + binary-searched windowed `MainViewState::render_virtualized_grouped_list` (`src/ui/views/main_view_grouped.rs`).
6. **Removed Competing 8ms Scroll Timer (`src/ui/components/bouncy_scroll.rs`)**
   - **Fix Applied:** Scroll physics and smooth exponential target interpolation (`SMOOTH_SCROLL_SPEED = 24.0`, `SPRING_STIFFNESS = 220.0`, `SPRING_DAMPING = 32.0`) run on a single VSync clock driven by `AppWindow::render()`.

### Visual Parity, UX, Correctness & Cross-Platform Fixes
7. **Enabled Windows 11 Mica / Mica Alt & Unibody Translucent Surfaces (`src/main.rs`, `src/ui/constants.rs`, `src/wallpaper_mica.rs`, `src/ui/components/app_background.rs`)**
   - **Fix Applied:** `main.rs` sets `WindowBackgroundAppearance::Opaque` (or `Transparent` if `transparent_window` is enabled — GPUI `0.2.2` only exposes `Opaque`/`Transparent`/`Blurred`) paired with `window_vibrancy::apply_tabbed`/`apply_mica` and per-frame slidable `wallpaper_mica` composited in 5-arg `AppBackground::build`. Updated `UiConstants` tokens (`BG_MICA_ROOT_RGBA = 0x1F1F1FA6`, `BG_MAIN_RGBA = 0xFFFFFF0D`, `BG_MAIN_MICA_ALT_RGBA = 0x161616D4`, `BG_UNIBODY_LAYER_RGBA = 0xFFFFFF0A`, `BG_FLYOUT_MICA_RGBA = 0x202020F0`, `CARD_STROKE_RGBA = 0xFFFFFF0F`), `"Segoe UI Variable Text"`, and `"Segoe Fluent Icons"`.
8. **Natural Sort, Real Timestamps & Status Bar Git Badge (`src/ui/views/helpers.rs`, `src/ui/components/status_bar.rs`)**
   - Implemented zero-allocation `natural_cmp`, $O(1)$ civil-from-days `format_system_time`, and `#status-git-branch` / selection byte-size rendering.
9. **2026-11 Stability, UI & Security Rectification Round (`src/`, `examples/`, `Cargo.toml`)**
   - Offloaded blocking COM/Win32/fs operations (`load_classic_entries`, `invoke_classic`, Recycle Bin restore/empty/delete, `load_tab_thumbnails`, `git_clone`, bulk rename, `tag_service` counts, `columns_view` folder caches, `main_view_home` KnownFolders & drives) off the GPUI UI thread onto `cx.background_executor()` / `OnceLock`.
   - Fixed `0xRRGGBBAA` color-byte-order swaps (`splash_screen.rs`, `dialogs.rs`), toast overlap stacking (`status_center.rs`), `AltGr` (`ctrl && !alt`) in `text_input.rs`, vertical splitter math & sidebar tooltip alignment in `app_render.rs`, `ShellExecuteW` UAC admin elevation & non-clobbering `DuplicateItem`, virtual/archive paste guards, `.lnk` bounds validation in `sidebar_state.rs`, and `quick-xml 0.41` attribute normalization in `preview_service.rs`.
   - Achieved `cargo check --all-targets` and `cargo clippy --all-targets -- -D warnings` clean zero-warning builds and verified `1,183 passed; 0 failed; 24 ignored` in `cargo test --lib`.
10. **Restored Cross-Platform Compilation (`Cargo.toml`, `examples/office_probe.rs`, `src/`)**
    - Gated `windows`, `windows-core`, and `winreg` under `[target.'cfg(windows)'.dependencies]`, kept core UI components enabled on macOS/Linux, added `:memory:` SQLite fallback for `tags.db`, and guarded Win32-only APIs/examples cleanly.

### Dead Code & Useless File Cleanup
- Removed orphaned/stale files: `src/ui/components/navigation_bar.rs.bak`, `src/ui/views/minimal_list_view.rs`, `src/ui/components/icons.rs`, `src/ui/dialog_services/file_operation_dialog.rs`, `locales/en.ftl`, `all_files.txt`, `compile_errors.txt`, `errors.txt`, and stale `logs/`.
- Cleaned dead duplicate view helpers and build/clippy lints across `src/`.

---

## 2. Remaining Architectural Refactoring Targets (Tracked in `docs/tasks/HERMES_EXECUTION_PLAN.md`)

1. **Decompose `src/app.rs` (9,098 lines) & `src/app_actions.rs` (5,963 lines):**
   - Split `AppWindow` methods and `dispatch_action` into domain-specific modules (`actions_file.rs`, `actions_nav.rs`, `actions_tab.rs`, `actions_view.rs`, `watchers.rs`, `drag_drop.rs`).
2. **Async `UndoableAction` Trait (`src/core/undo_redo.rs`):**
   - `UndoRedoManager` already provides `CreateItemAction`, `CopyFilesAction`, `MoveFilesAction`, `DeleteToTrashAction`, and `pop_undo_action`/`pop_redo_action` state helpers for off-thread orchestration; migrate the underlying `UndoableAction::undo`/`redo` trait methods from synchronous `std::fs` to async `tokio::fs`.
3. **Unify Icon & Thumbnail Cache Lookups (`src/app_state.rs` & `src/domain/thumbnail_cache.rs`):**
   - `AppState::icon_cache` (`LruCache` capped at `8,192`) and `AppState::thumbnail_cache` (`ThumbnailCache` capped at `4,096`) are both bounded; unify them into a single coherent lookup/invalidation layer.
