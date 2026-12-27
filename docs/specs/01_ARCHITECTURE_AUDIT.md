# 01 — Architecture Audit & Code Rectification Report (`files-rs` GPUI Edition)

**Target Repository:** `files-rs` + `crates/files-core` (Rust `edition = "2024"`, `gpui = "0.3.0"`, `gpui_platform = "0.3.0"`, `tokio = "1.55"`, `rayon = "1.12"`, `walkdir = "3.1.1"`, `notify = "9.0.1"`, `parking_lot = "0.13"`, `git2 = "0.22.0"`, `rusqlite = "0.44"`, `lru = "0.19"`, `zip = "9.10.1"`, `sevenz-rust2 = "0.30"`, `lzma-rust2 = "0.27"`, `oxipng = "10"`, `sha2 = "0.11"`, `blake3 = "1.8"`, `md-5 = "0.11"`, `portable-pty = "0.9"`, `lopdf = "0.48"`, `pdf-render = "2.0.2"`, `pdfium-render = "0.9"` [optional], `rodio = "0.23"`, `betteroffice-{docx,xlsx,pptx} = "0.5"`, `quick-xml = "0.43"`, `resvg = "0.49"`, `sentry = "0.49"` [optional], `[target.'cfg(windows)'.dependencies]`: `windows = "0.101"`, `windows-core = "0.101"`, `winreg = "0.56"`)  
**Reference Baselines:**
- **Visual, UX & Feature Reference:** `Files-community/` (`Files.App` WinUI 3 / Windows App SDK)
- **GPU Rendering & Layout Reference:** `zed/` (`crates/gpui` hybrid immediate/retained GPU UI, `uniform_list`, Taffy layout)
- **Frontend Strategy:** **GPUI-first** cross-platform implementation (Slint port deferred to a future phase)

---

## 1. Executive Summary

An exhaustive audit of the `files-rs` workspace (**`files-rs` (`src/core/`, `src/domain/`, `src/storage/`, `src/platform/`, `src/config/`, `src/localization/`, `src/ui/`, `src/wallpaper_mica.rs`, `src/app/`, `src/app_actions/`, `src/app*.rs`) + `crates/files-core/src/` (28 headless core modules)**) was conducted against the four core technical mandates:
1. **Visual & Behavioral Parity with `Files-community`** (Windows 11 Fluent Unibody Design, DWM + `wallpaper_mica` compositing, `Segoe UI Variable Text`, `Segoe Fluent Icons`, `#FFFFFF0F` 1px card strokes, natural alphanumeric sorting, real timestamp formatting, and Git status badges).
2. **Locked >120 FPS / 144 Hz Frame Pacing** (`< 6.94 ms` frame budget, single-clock VSync smooth-scroll & spring physics, WinUI 3 cubic-bezier easing, `uniform_list` virtualization for flat views, and binary-searched windowed `render_virtualized_grouped_list` for variable-height grouped views).
3. **Ultra-Low Memory Footprint** (`< 60–80 MB` active working set on standard folders, `< 120 MB` on 50,000+ file directories, bounded `<= 32 MB` raw RGBA thumbnail cache, `4,096`-entry `ThumbnailCache`, `8,192`-entry `AppState::icon_cache`, `256`-entry `tab_thumbnail_cache`).
4. **Cross-Platform Portability & Zero Main-Thread Blocking** (clean `#[cfg(windows)]` target separation so Windows, macOS, and Linux build cleanly; cooperative `CancelGuard` cancellation across both Primary and Secondary panes; $O(1)$-indexed batch metadata enrichment; offloaded Win32 COM/RecycleBin/classic-menu/preview workers; and single-pass Git repository status scanning).

Critical/high-severity bugs identified across audits (`2026-10` through `2026-12-27`, commit `08d127a`) have been rectified directly in `src/` and `crates/files-core/src/`, including:
- `CREATE_NO_WINDOW` (`0x0800_0000`) on background Windows CLI spawns (`net.exe`, `powershell`, `manage-bde`, `ffmpeg`, `pdftoppm`, etc.) eliminating console popup flashes (`2a0c7ee`).
- Eliminated re-entrant `view.read(cx)` entity borrow panics (`0xc0000409`) inside `DialogsView::build` / `build_context_menu_dialog` (`2a0c7ee`).
- Live event-driven `portable-pty` + `VtScreen` `F4` terminal drawer with auto-`cd` and 60 ms version polling replacing the 165 Hz idle spin (`4bb6955`, `a91334b`, `08d127a`).
- Streaming `File::seek` ISO 9660 reader eliminating full-file RAM reads (`a91334b`).
- Non-blocking coalesced background writer thread for `AppConfig::save()` (`08d127a`) and bounded thread-local `FxHashMap` cache in `format_system_time` (`08d127a`).
- Zero-warning `cargo check --workspace --all-targets` and `cargo clippy --workspace --all-targets -- -D warnings`, with **`1,325` passing unit tests** (`158` in `files-core` + `1,167` in `files-rs`, `25` ignored, `0` failed).

---

## 2. File-by-File Audit & Rectifications Applied in `src/`

### 2.1 Window Backdrop, Fluent Tokens & Surface Layering

| File | Disparity / Bug Found | Rectification Applied in Code |
| :--- | :--- | :--- |
| `src/main.rs` & `src/wallpaper_mica.rs` | Initially always called `apply_mica` regardless of `mica_alt`, gated `Logger::init()` behind `#[cfg(windows)]`, and hit GPUI/DWM accent conflicts when using `Blurred`/`Transparent` with Win11 Mica. Also GPUI `0.2.2` only exposes `Opaque`/`Transparent`/`Blurred` (no `MicaAltBackdrop`/`MicaBackdrop` variants). | Set `WindowBackgroundAppearance::Opaque` (or `Transparent` when `transparent_window` is true) so legacy Win32 accent policies do not fight `DWMWA_SYSTEMBACKDROP_TYPE`; wired `window_vibrancy::apply_tabbed(&*window, Some(true))` for `mica_alt` and `apply_mica(&*window, Some(true))` otherwise; added cached per-frame slidable `wallpaper_mica` blurred wallpaper; enabled `Logger::init()` and `tags.db` (`:memory:` fallback) on all platforms with cross-platform root path fallback. |
| `src/ui/constants.rs` | Legacy opaque `0xFF` fills and older `"Segoe UI"` / `"Segoe MDL2 Assets"` fonts prevented Fluent Unibody translucency and Win11 icon glyphs. | Updated to `"Segoe UI Variable Text"` and `"Segoe Fluent Icons"`, Unibody translucent tokens (`BG_MICA_ROOT_RGBA = 0x1F1F1FA6`, `BG_MAIN_MICA_ALT_RGBA = 0x161616D4`, `BG_UNIBODY_LAYER_RGBA = 0xFFFFFF0A`, `BG_MAIN_RGBA = 0xFFFFFF0D`, `BG_SIDEBAR_RGBA = 0xFFFFFF0A`, `BG_NAV_BAR_RGBA = 0xFFFFFF0A`, `BG_TOOLBAR_RGBA = 0xFFFFFF08`, `BG_TAB_BAR_RGBA = 0x00000000`, `BG_STATUS_BAR_RGBA = 0x00000000`, `BG_FLYOUT_MICA_RGBA = 0x202020F0`, `CARD_STROKE_RGBA = 0xFFFFFF0F`, `SURFACE_STROKE_FLYOUT_RGBA = 0xFFFFFF1F`). |
| `src/ui/components/app_background.rs` | Originally ignored backdrop/image parameters and returned a plain `div().size_full()`. | Updated 5-argument `AppBackground::build(folder_bg, mica_enabled, mica_alt, mica_geo, children)` to render cached `wallpaper_mica` imagery, apply Mica / Mica Alt surface tint, and layer optional per-folder background images (`desktop.ini`). |
| `src/ui/components/status_bar.rs` | `StatusBarState.git_branch` was populated during navigation (`app_navigation.rs`), but `StatusBarView::build` never rendered it. | Added the `#status-git-branch` Fluent badge (`\u{E8AD}` + branch name), item/selection size summary, zoom controls, and view-mode flyout. |

### 2.2 Directory Navigation, Thread Contention & Algorithmic Bottlenecks

| File | Disparity / Bug Found | Rectification Applied in Code |
| :--- | :--- | :--- |
| `src/app_state.rs` & `src/app_navigation.rs` | `CancelGuard` was unwired from `navigate()`, causing rapid folder clicks to race. | Added both `nav_cancel_guard` and `nav_cancel_guard_secondary` to `AppState` and wired cancellation tokens across `navigate()`, `navigate_pane()`, and Recycle Bin background loads. |
| `src/app_navigation.rs` (Phase 2) | Phase 2 iterated in 100-item chunks doing $O(N^2)$ linear `.find()` scans and full vector clones on 50k directories. | Indexed items as `Vec<(usize, FilesPath)>` in Phase 1, batched in `2,048`-item chunks, and applied metadata via `apply_enriched_batch_to_view` (direct `items.get_mut(idx)` path-verified fast path with lazy `HashMap` fallback if re-sorted during load). Also emits `FileType::Symlink` and surfaces `read_dir` errors via `push_toast`. |
| `src/domain/git_service.rs` & `src/app_navigation.rs` (Phase 2.5) | Looping per-file `Repository::discover` caused $O(N)$ repository opens. | `GitService::get_directory_statuses(&dir_path)` opens the repo once and runs a single `repo.statuses(Some(&mut opts))` pass returning `HashMap<FilesPath, GitFileStatus>`. |
| `src/app.rs`, `src/app_actions.rs`, `src/ui/components/dialogs.rs`, `src/ui/views/columns_view.rs`, `src/ui/views/main_view_home.rs` | Blocking Win32/COM/fs work (`load_classic_entries`, `invoke_classic`, Recycle Bin ops, `load_tab_thumbnails`, `git_clone`, tag counts, Columns sibling/child reads, Home drives/KnownFolders) ran on the UI thread during handlers or `render()`. | Offloaded heavy Win32/COM/filesystem work onto `cx.background_executor()` and cached Home paths/Columns caches (`OnceLock` / async refresh helpers) so `render()` stays non-blocking. |

### 2.3 Virtualization, Sorting, Timestamps & Animation Physics

| File | Disparity / Bug Found | Rectification Applied in Code |
| :--- | :--- | :--- |
| `src/ui/views/details_view.rs`, `list_view.rs`, `grid_view.rs`, `columns_view.rs`, `main_view_grouped.rs` | Hardcoded `"—"` for `Date Modified`, unvirtualized grouped lists, and missing List/Cards/Tree view modes. | Wired $O(1)$ `format_system_time`; flat views (`Details`, `List`, `Cards`, `Grid`, `Columns`, `Tree` inside `details_view.rs`) use `uniform_list`; variable-height grouped views use `GroupedItemType` + binary-searched windowed `render_virtualized_grouped_list` (`main_view_grouped.rs`). |
| `src/ui/views/helpers.rs`, `src/ui/views/main_view.rs`, `src/app_render.rs` | Sorting allocated lowercase `String`s per comparison (`O(N log N)` allocations) with ASCII ordering (`file10 < file2`), and `app_render.rs` looped year-by-year from 2000 for tooltip timestamps. | Implemented zero-allocation `natural_cmp` and $O(1)$ `format_system_time` across views and tooltips; fixed `Path::extension()` handling on extensionless/dot files. |
| `src/ui/components/bouncy_scroll.rs` | Detached `8ms` timer loop fought `AppWindow::render()`'s `tick_bouncy_scrolls()` on 144 Hz monitors. | Removed detached timer loop; unified on single-clock VSync `tick_bouncy_scrolls()` with exponential smooth scrolling (`SMOOTH_SCROLL_SPEED = 24.0`), critically damped overscroll spring (`SPRING_STIFFNESS = 220.0`, `SPRING_DAMPING = 32.0`), and WinUI 3 `fluent_entrance_ease`/`fluent_exit_ease`. |

### 2.4 Memory Bounds & Cache Eviction

| File | Disparity / Bug Found | Rectification Applied in Code |
| :--- | :--- | :--- |
| `src/platform/windows/thumbnail_service.rs` | Cached up to 2,000 raw 256×256 RGBA bitmaps (**524 MB** max). | Capped at `MAX_RAW_BITMAP_CACHE_ENTRIES = 128` (**32 MB ceiling**), added persistent `StaThumbnailPool`, switched Windows `resize_and_pad` downscaling to `FilterType::Triangle` (`Lanczos3` non-Windows / HICON upscale), and added cross-platform `image` fallback. |
| `src/domain/thumbnail_cache.rs`, `src/app_state.rs`, `src/app.rs`, `src/ui/components/bounded_image_cache.rs` | `ThumbnailCache` allowed `1_000_000` entries + leaked duplicate `HashMap` without eviction; `AppState::icon_cache` & `tab_thumbnail_cache` lacked caps. | Capped `ThumbnailCache` at `4,096` with hash-disambiguated `(size, mtime)` disk keys, `AppState::icon_cache` at `8,192`, `tab_thumbnail_cache` at `256`, and ordered `BoundedImageCache` LRU eviction prior to resize. |

### 2.5 Cross-Platform Hygiene (`Windows`, `macOS`, `Linux`)

| File | Disparity / Bug Found | Rectification Applied in Code |
| :--- | :--- | :--- |
| `Cargo.toml` | Listed `windows` unconditionally under `[dependencies]`. | Moved `windows`, `windows-core`, and `winreg` under `[target.'cfg(windows)'.dependencies]`. |
| `src/app_render.rs`, `src/app_navigation.rs`, `src/core/`, `examples/office_probe.rs` | Inconsistent `#[cfg(windows)]` gates hid Sidebar or broke Unix compilation. | Kept `SidebarView`, `SidebarSplitter`, `NavigationBarView`, `ToolbarView`, `StatusBarView`, and all 6 view modes cross-platform; guarded Win32 APIs and provided macOS (`open`) / Linux (`xdg-open`) + `UserDirs` fallbacks. |

### 2.6 Dead Code & Useless File Cleanup

1. **Removed Orphaned / Stale Files:**
   - `src/ui/components/navigation_bar.rs.bak`
   - `src/ui/views/minimal_list_view.rs`
   - `src/ui/components/icons.rs`
   - `src/ui/dialog_services/file_operation_dialog.rs`
   - `locales/en.ftl` (superseded by `locales/en/messages.ftl`)
   - `all_files.txt`, `compile_errors.txt`, `errors.txt`, and stale `logs/`
2. **Removed Duplicate / Dead Code:**
   - Cleaned ~1,100 lines of dead duplicate methods in `main_view.rs`, `main_view_grouped.rs`, `dialogs_settings.rs`, and eliminated compiler/Clippy lints across the crate (`cargo clippy --all-targets -- -D warnings` exits 0 cleanly). Note: `Cards` view was never a standalone `cards_view.rs`; both `List` and `Cards` live in `src/ui/views/list_view.rs` (`Tree` lives inside `src/ui/views/details_view.rs`).

---

## 3. Audit of Test Suite & Verification Improvements

### 3.1 Verification Hygiene
- Resolved test-safety hazards so `cargo test --lib` does not spawn destructive dialogs or shell commands (`format_drive_service`, `network_locations_service` gated appropriately under `#[cfg(test)]`).
- Restored SemVer/fallback assertions in `core::update_service` and real byte-length/path assertions across `core/`, `domain/`, `storage/`, and `ui/`.
- Current `cargo test --workspace --lib` suite runs **1,305 unit & integration tests** (**1,280 passed** = `136` in `files-core` + `1,144` in `files-rs`, **0 failed**, **25 ignored** Windows-interactive/shell tests).

### 3.2 High-Signal Production Tests Added & Active in `src/`
- `src/ui/views/helpers.rs`: `test_natural_cmp_numeric_ordering`, `test_natural_cmp_leading_zeros`, `test_format_system_time_epoch_and_none`, `bench_natural_sort_50k_filenames_under_budget`
- `src/core/perf/cancellable_load.rs`: `test_rapid_navigation_cancels_all_intermediate_tokens`
- `src/domain/git_service.rs`: `test_get_directory_statuses_batch`
- `src/domain/thumbnail_cache.rs`: `test_thumbnail_cache_new_and_bounded_capacity`, `test_thumbnail_cache_lru_eviction`, `test_sanitize_path_collision_free`
- `src/app_state.rs`: `test_icon_cache_lru_cap_bounds_session_growth`
- `src/ui/components/bouncy_scroll.rs`: `test_fluent_cubic_bezier_curves`, `test_spring_settles_without_overshoot_explosion`, `test_smooth_target_interpolation_no_double_scroll`, `test_no_scroll_when_content_fits_viewport`
- `src/ui/components/status_bar.rs`: `test_status_bar_format_size`, `test_status_bar_state_sync`
