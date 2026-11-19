# Project: Rust-GPUI File Explorer (Files-Rust)

## Objective

A fast, memory-efficient, cross-platform, idiomatic Rust port of the `Files` (`Files-community`) file manager built on Zed's **GPUI (`0.2.2`)** GPU-accelerated UI framework.
- **Primary UI Focus:** **GPUI implementation** (`src/ui/`, `src/app*.rs`) targeting locked **120+ FPS / 144 Hz** frame pacing (`< 6.94 ms` frame time), `< 60–80 MB` idle/standard working set (`< 120 MB` at 50,000+ items), and pixel-accurate Windows 11 Fluent Design (Mica / Mica Alt, `#FFFFFF0F` 1px card strokes, `Segoe UI Variable Text`, `Segoe Fluent Icons`).
- **Deferred Port:** Any alternative frontend (such as Slint) is deferred to a future port after the GPUI implementation and core engine are 100% complete.
- **Cross-Platform Mandate:** While Windows 11 receives native Win32/COM/Shell/Mica integration (`#[cfg(windows)]`), all core navigation, views, sidebar, toolbar, status bar, thumbnails, and file operations must compile and run cleanly on **Windows, macOS, and Linux**.

## Core Stack (Rust 2024 Edition)

- **UI & GPU Pipeline:** `gpui = "0.2.2"` (DirectX / Metal / Vulkan / Blade hardware-accelerated rendering, `uniform_list` for flat views, `render_virtualized_grouped_list` for variable-height grouped views).
- **Window Vibrancy & Mica:** `window-vibrancy = "0.8.1"` (`apply_tabbed` for Mica Alt, `apply_mica` for standard Mica) paired with `WindowBackgroundAppearance::Opaque` (or `Transparent` when `transparent_window` is enabled) so legacy accent policies do not fight DWM backdrop composition, plus in-app `wallpaper_mica` blurred wallpaper compositing.
- **Async & Parallel Runtime:** `tokio = "1.53"`, `rayon = "1.12"`, `jwalk = "0.9.0"`.
- **Database & Caching:** `rusqlite = "0.40"` (bundled SQLite for `tags.db`, with automatic `:memory:` fallback), `lru = "0.18"` (strictly bounded in-memory caches).
- **Windows Shell Interop (`[target.'cfg(windows)'.dependencies]`):** `windows = "0.62"`, `windows-core = "0.62"`, `winreg = "0.56"`.

## Project Structure
```text
src/
├── main.rs                # Entry point, DWM Mica/Mica Alt backdrop + wallpaper_mica setup, cross-platform root path
├── lib.rs                 # Crate root, module declarations
├── wallpaper_mica.rs      # Blurred desktop wallpaper cache & per-frame Mica slide geometry (`MicaGeo`)
├── app.rs                 # AppWindow lifecycle, keyboard/mouse/drag events, watchers, action dispatch
├── app_state.rs           # AppState, Entity handles, primary/secondary CancelGuard, bounded caches
├── app_render.rs          # Root Render impl, Mica AppBackground, overlays, opt-in FPS telemetry
├── app_navigation.rs      # 4-phase progressive directory loader, CancelGuard, batch Git scan, archive browsing
├── app_actions.rs         # File/tab/pane/preview/recycle-bin/dialog action handlers & toast notifications
├── config/                # AppConfig, SettingsModel, per-folder preferences
├── core/                  # Cross-platform core logic, perf utilities (CancelGuard, mmap), IPC, Undo/Redo, updates
├── domain/                # FileItem metadata, GitService, TagService, bounded ThumbnailCache, SearchService
├── localization/          # Fluent (.ftl) i18n manager (`locales/{en,es,fr}/messages.ftl`)
├── platform/              # OS-specific integrations (Windows COM/Shell/MediaFoundation, cross-platform fallbacks)
├── storage/               # LocalFileSystem, ArchiveService, PreviewService (PDF/Office/Hex/CSV), folder sizes, ADS
└── ui/                    # GPUI User Interface
    ├── constants.rs       # Fluent design tokens, Unibody translucent Mica surface colors, typography
    ├── components/        # TabBar, NavigationBar, Sidebar, Toolbar, StatusBar, StatusCenter, TextInput, BouncyScroll, AppBackground, Dialogs
    ├── dialog_services/   # CustomPropertiesDialog, DecompressDialog, AdaptiveView, FileTooLarge, Shortcut, Credentials
    └── views/             # Virtualized Details, List/Cards, Grid, Columns, Tree, MainViewGrouped, MainViewPreview, MainViewHome, MainViewRecycle, Helpers
```

## Non-Negotiable Engineering Invariants

1. **Zero Main-Thread Blocking:** Never run uncached `std::fs`, `git2`, or Shell COM calls on the UI thread during `render()`. Use `cx.background_executor()` and `CancelGuard` (`nav_cancel_guard` / `nav_cancel_guard_secondary`) to abort stale loads on rapid navigation.
2. **Strict Viewport Virtualization:** Flat file views (`details_view`, `list_view` for `List`/`Cards`, `grid_view`, `columns_view`, and `Tree` in `details_view`) use GPUI's `uniform_list`, and variable-height grouped views use binary-searched windowed `render_virtualized_grouped_list` (`main_view_grouped.rs`) so layout and GPU cost remain $O(\text{viewport rows})$.
3. **Bounded Memory Caches:** Never allocate unbounded `HashMap` or multi-million-entry caches for bitmaps. Raw RGBA bitmaps in `ThumbnailService` are capped at `128` entries (`<= 32 MB`), path-level `ThumbnailCache` at `4,096` entries, `AppState::icon_cache` at `8,192` entries, and `tab_thumbnail_cache` at `256` entries.
4. **Single-Clock Animation Physics:** Drive scroll momentum and spring physics exclusively from `AppWindow::render()` (`tick_bouncy_scrolls`) at the monitor's native VSync rate. Never spawn detached `8ms` timer loops that fight the render loop.
5. **Cross-Platform `#[cfg(windows)]` Hygiene:** Keep `windows`, `windows-core`, and `winreg` under `[target.'cfg(windows)'.dependencies]` and never hide core UI components (`SidebarView`, `StatusBarView`, `NavigationBarView`) behind `#[cfg(windows)]`.

---

# Behavioral Guidelines

## 1. Think Before Coding
- Verify assumptions against `Files-community/` and `zed/` reference implementations in the repo, and consult `docs/specs/` and `docs/tasks/HERMES_EXECUTION_PLAN.md`.
- Surface tradeoffs early and prefer simple, deterministic data flow.

## 2. Simplicity First
- Minimum code that solves the problem cleanly.
- Delete dead/duplicate view implementations instead of leaving commented-out or unreachable methods.

## 3. Surgical Changes
- Touch only what is needed to achieve the goal and clean up any orphaned imports or files created by your changes.

## 4. Goal-Driven Execution & High-Value Testing
- Write unit and performance tests that exercise **real production functions** (`natural_cmp`, `format_system_time`, `GitService::get_directory_statuses`, `ThumbnailCache` LRU eviction, `BouncyScrollState::tick_spring`) rather than tautological tests on local structs.
