# Files-RS — Comprehensive Feature Parity & Engineering Audit (`TODO.md`)

> **Legend:**
>
> * `[x]` **Implemented & Wired End-to-End** — Functional in both backend logic and the live GPUI `AppWindow` UI.
> * `[~]` **Half-Baked / Scaffolded / Partially Wired** — Structs, services, or unit tests exist in `src/`, but integration with live `AppWindow` flows or full Win32 parity is partial.
> * `[ ]` **Missing / Not Implemented** — Feature present in `Files-community` (`Files.App`) that has not yet been built in `files-rs`.

## 0. Executive Summary of Codebase State (`2026-11` Audit)

| Subsystem | Status | Working End-to-End (`[x]`) | Half-Baked / Partial (`[~]`) | Missing vs. `Files-community` (`[ ]`) |
| :--- | :--- | :--- | :--- | :--- |
| **Window Chrome, Mica & Tab Bar** | **Complete** | Custom Win32 caption drag/snap/maximize, DWM Mica / Mica Alt + `wallpaper_mica` slide backdrop, WinUI 3 Unibody `TabBar` (`96..210px` tabs, `42px` pinned tabs, smooth scroll with edge fades & overflow badges, floating drag pill, detach to new window, `WindowTabRegistry` cross-window docking, file-drag onto tabs & `+` button, hover preview card, Tab Context Menu, Open Tabs flyout) | Compact Overlay window (`compact_overlay.rs`) only toggles sidebar state without `HWND_TOPMOST` / PiP window resize | Native Win11 Snap Layouts flyout on maximize button hover (`HTMAXBUTTON`) |
| **File Views (`Details`, `List`, `Cards`, `Grid`, `Columns`, `Tree`)** | **Complete** | All 6 `ViewMode`s virtualized (`uniform_list` for flat views; `GroupedItemType` + binary-searched windowed `render_virtualized_grouped_list` for variable-height grouped views), stepped `80..300px` `Grid` tiles (`20px` steps), `List` multi-column wrap, `Cards`, 3-column Miller `Columns` (with async sibling/child caches), collapsible `Tree`, marquee lasso selection, `Shift`/`Ctrl` multi-select, inline `F2` rename with `RenameConflict` modal | `AdaptiveViewService` (`ui/dialog_services/adaptive_view.rs`) is not wired to auto-switch layout on navigation | Column drag-reorder in `Details` header; arbitrary N-depth horizontal scrolling Miller columns |
| **Dual-Pane / Split View** | **Solid** | Independent `Primary` & `Secondary` panes (`Horizontal`/`Vertical` split via `DualPaneSplit`), independent navigation + per-pane back/forward/up history flyouts, draggable splitter (`20%..80%`), `Tab`/`F6` focus switch, promote-on-close (`CloseActivePane`), `SwapPanes` | Cross-pane drag-and-drop file copy/move directly between `Primary` and `Secondary` panes | Synchronized dual-pane scrolling / compare folders mode |
| **Scroll & Spring Physics** | **Complete** | Single-clock VSync `tick_bouncy_scrolls()` in `AppWindow::render()`, WinUI 3 smooth exponential target scrolling (`SMOOTH_SCROLL_SPEED = 24.0`), critically-damped overscroll spring (`SPRING_STIFFNESS = 220.0`, `SPRING_DAMPING = 32.0`), strict content-vs-viewport clamping | Custom draggable visual scrollbar thumb in `Grid`/`List`/`Columns` views | Horizontal scrollbar in `List` view when columns overflow horizontally |
| **Keyboard Navigation & Shortcuts** | **Solid** | Case-insensitive `ActionRegistry`, 2D arrow navigation (`Grid`, `List`, `Columns`, `Tree`), `Shift+Arrow` range select with auto-scroll, `PageUp`/`PageDown`, `Home`/`End`, `Space`, type-ahead file jump, `Menu`/`Shift+F10` context menu, `Ctrl+Shift+C`, `Ctrl+1..9`, `Ctrl+Shift+Left/Right`, `Ctrl+Enter`/`Shift+Enter`/`Alt+Enter`, `DuplicateItem`, modal key-sink guard | Interactive Settings keybinding recorder capture & persistence | User-customizable multi-chord macros & keymap profiles |
| **Storage, Transfers, Archives & Undo/Redo** | **Solid** | 4-phase cancellable directory loading (`CancelGuard` + $O(1)$ batching + off-thread `read_dir` error toasts), 12-format archive virtual browsing + Fluent extraction (`decompress_dialog.rs`), `ProgressEngine` copy/move/delete jobs with Pause/Resume & `SpeedTracker`, `StatusCenter` notification center + SpeedGraph + floating toasts, `TaskbarProgressService` (`ITaskbarList3`), `UndoRedoManager` for Create/Rename/Copy/Move/Delete + `pop_undo_action`/`commit_undo_*` | `DebouncedFileWatcher`, `ConflictResolutionService` (`DialogType::Conflict`), `FileLockService` (RestartManager stub), and `BulkOps` advanced rules not yet wired into live jobs; missing `BulkRenameAction` undo & async trait `undo`/`redo` | Native `IFileOperation` COM shell transfer engine; FTP/SFTP/WebDAV remote VFS |
| **Windows Shell & OLE Integration** | **Partial** | Outbound OLE drag (`SHCreateDataObject` + `CF_HDROP` + `SHDoDragDrop`), OS `CF_HDROP` clipboard copy/cut/paste, inbound `ExternalPaths` drop (desktop/browser -> tabs/breadcrumbs), Win32 `IContextMenu` classic verbs + inline STA icon loading, `ThumbnailService` (`StaThumbnailPool`), `CustomPropertiesDialog`, `RecycleBinService` (async), `DriveService`, `CloudDriveService`, `WslService`, `WallpaperService`, `RunAsService` (`runas`) | `JumpListService`, `QuickAccessService`, `RecentItemsService`, `ShellNewService`, `BitLockerService`, `MtpDeviceService`, `DefaultFileManagerService`, `ToastService`, `FormatDriveService`, `StartMenuPinService` not yet wired into live UI triggers; `ads.rs` stream enumeration not implemented (`FindFirstStreamW`) | Live `IContextMenu2` owner-draw rendering; native Win32 Explorer file-dialog replacement DLLs in runtime installer |
| **Search & Omnibar** | **Complete** | `Omnibar` (`Path`, `CommandPalette >`, `Search ?`) with inline mode pills, Search filter pills (`.*` Regex, `Aa` Case, `Txt` Content, `Meta` Metadata, `Sub` Recursive), predictive inline `ghost_prediction` + 5s `DIR_COMPLETION_CACHE`, `%VAR%`/`~` expansion, `SimpleRegex`, multi-pattern wildcards (`*.rs;*.toml`, `!exclude`), full AQS (`kind:`, `ext:`, `size:`, `date:`, `tag:`, `is:`), `memmap2` content search, `ExtendedMetadataExtractor`, `jwalk` parallel deep search + `pre_search_items` restore | — | Windows Search Indexer (`Windows.Storage.Search` / OLE DB) OS service query |
| **Preview, Details & Shelf Panes** | **Complete** | Syntax-highlighted Code (UTF-8 safe), Markdown (inline formatting fixed), HTML, multi-page PDF rasterization (`pdfium-render` + `lopdf`), CSV/TSV scrollable tables (`Ctrl`/Shift horizontal wheel), Binary Hex/PE/ELF headers, Fonts, SQLite tables, Audio/Video (`MfPlayer` + `rodio` PCM + live `VideoFrame` + scrub/mute), WYSIWYG Office (`betteroffice-{docx,xlsx,pptx}`) + `OfficePreviewHost` (`IPreviewHandler` HWND), `Space` Peek/QuickLook/SeerPro, `Shelf` staging pane | Legacy `shell_preview_service.rs` & `rich_preview.rs` superseded scaffolds remain unwired | Interactive HTML/WebView2 live scriptable preview inside Info/Preview pane |
| **Git Integration** | **Partial** | Single-pass `git2` file status badges (`get_directory_statuses`), `#status-git-branch` badge in StatusBar, `git init`, async `git clone` dialog | Clicking `#status-git-branch` to open `Fetch`/`Pull`/`Push`/`Sync`/branch-switch popover | `GitHubLoginDialog` OAuth flow, commit history graph, stage/unstage/commit UI |

---

## 1. Completed Core Features & Fixes (`2026-10` through `2026-11`)

- [x] **Scroll Clamping & Single-Clock VSync Physics (`src/ui/components/bouncy_scroll.rs`, `src/app_render.rs`):**
  - [x] Strict `content_height <= viewport_height + 1.0` clamping prevents idle scroll or rubber-band drift in Sidebar and MainView.
  - [x] Unified on single-clock VSync `tick_bouncy_scrolls()` driven from `AppWindow::render()` (WinUI 3 exponential `target_offset` glide + critically-damped overscroll spring + `post_settle_cooldown` wake).
  - [x] `.with_sizing_behavior(ListSizingBehavior::Auto)` on flat `uniform_list` views and binary-searched windowed virtualization (`render_virtualized_grouped_list` in `main_view_grouped.rs`) for variable-height grouped views.

- [x] **Chrome, Unibody Mica & Tab Bar (`src/main.rs`, `src/wallpaper_mica.rs`, `src/ui/components/tab_bar.rs`):**
  - [x] GPUI `WindowBackgroundAppearance::Opaque` + `window_vibrancy::apply_tabbed`/`apply_mica` + cached full-screen `wallpaper_mica` slide composited via 5-arg `AppBackground::build`.
  - [x] Responsive `compute_strip_metrics` (`TAB_MIN_W = 96.0`, `TAB_MAX_W = 210.0`, `PINNED_TAB_W = 42.0`), caption buttons protected down to `500×340` min window size, smooth tab strip scroll, drag reorder, cross-window detach & `WindowTabRegistry` docking, pinning, and `load_tab_thumbnails` off-thread generation (`256`-entry cap).

- [x] **Independent Dual-Pane / Split View (`src/app_state.rs`, `src/app_navigation.rs`, `src/app_render.rs`, `src/app_actions.rs`):**
  - [x] Independent `secondary_view` & `secondary_file_items`, `nav_cancel_guard_secondary`, `Secondary` back/forward history flyouts, Horizontal & Vertical splitter dragging (`0.20..0.80`), `Tab`/`F6` focus toggle, `CloseActivePane`, `SwapPanes`, and synchronized `pane_layout` toggles.

- [x] **All 6 Virtualized File Views, Selection & Keyboard Parity (`src/ui/views/*.rs`, `src/app.rs`, `src/core/action_registry.rs`):**
  - [x] `Details`, `List` (multi-column horizontal wrap), `Cards`, `Grid` (stepped `80..300px` tiles), `Columns` (3-column Miller with async sibling/child directory caches), and `Tree` (collapsible DFS hierarchy inside `details_view.rs`).
  - [x] Live rubber-band marquee selection, `Shift`/`Ctrl` multi-select, inline `F2` rename with collision detection (`RenameConflict`), type-ahead selection, and modal key-sink guard (`AltGr` safe `ctrl && !alt`).

- [x] **Native OLE Drag & Drop, Context Menus, Properties, Previews, Omnibar Search & Status Center:**
  - [x] Outbound OLE `SHCreateDataObject` + `CF_HDROP` + `SHDoDragDrop`, OS `CF_HDROP` clipboard interop, and inbound `ExternalPaths` drop handling on tabs/breadcrumbs (excluding self/same-parent & cancelling stale indicator).
  - [x] Files-canonical context menus + async STA classic `IContextMenu` ("Show more options") + `CustomPropertiesDialog` + async Recycle Bin (`restore`, `empty`, `delete`) using `original_path` identity.
  - [x] Full `Omnibar` (`Path`/`>` Command Palette/`?` Search) with AQS/regex/wildcard/content/metadata search, `StatusCenter` Notification Center + `SpeedGraph` + `TaskbarProgressService` (`ITaskbarList3`), and real MediaFoundation/rodio/Pdfium/BetterOffice/`IPreviewHandler` previews.

---

## 2. Half-Baked, Scaffolded, or Partially Wired Modules (`[~]`)

### 2.1 Unwired Core & Storage Services
- [~] **Debounced File Watcher (`src/core/debounced_file_watcher.rs`):**
  - *Current state*: Implements configurable `Duration` coalescing with unit tests, but `AppWindow::start_file_watcher_for` (`src/app.rs`) still spawns a raw `notify::RecommendedWatcher`.
  - *Needed*: Wire `DebouncedFileWatcher` into `start_file_watcher_for` and apply incremental item deltas without full directory reloads.
- [~] **Conflict Resolution Service (`src/core/conflict_resolution.rs` & `src/ui/dialog_services/conflict_dialog.rs`):**
  - *Current state*: `ConflictResolutionService` and `DialogType::Conflict` exist, while `src/core/transfer.rs` (`run_copy_job` / `run_move_job`) does not prompt interactively on destination collision.
  - *Needed*: Pause transfer jobs on collision, open `DialogType::Conflict`, and resume with `Replace`, `Skip`, or `KeepBoth`.
- [~] **File Lock Detection (`src/core/file_lock_service.rs`):**
  - *Current state*: `FileLockService` holds `_session_handle: u64` / `_stub: u64`; `get_locking_processes`, `force_unlock`, and `shutdown_process` are stubs not hooked into failed deletes/moves.
  - *Needed*: Implement Win32 Restart Manager (`RmStartSession`, `RmRegisterResources`, `RmGetList`, `RmShutdown`).
- [~] **Bulk Rename & Undo/Redo Completeness (`src/core/bulk_ops.rs`, `src/core/undo_redo.rs`):**
  - *Current state*: `UndoRedoManager` tracks `CreateItemAction`, `RenameAction`, `CopyFilesAction`, `MoveFilesAction`, `DeleteToTrashAction` and exposes `pop_undo_action`/`pop_redo_action`, while `BulkRenameAction` is missing, `execute_bulk_rename` uses basic find/replace rather than full `bulk_ops.rs` patterns, and `UndoableAction::undo`/`redo` trait methods remain synchronous `std::fs`.
  - *Needed*: Wire `bulk_ops.rs` pattern/numbering/case UI, add `BulkRenameAction`, and migrate `UndoableAction` trait methods to `tokio::fs`.
- [~] **NTFS Alternate Data Streams & Desktop.ini Icon/Name Overrides (`src/storage/ads.rs`, `src/platform/windows/desktop_ini_service.rs`):**
  - *Current state*: `ads.rs` returns an unimplemented error for Win32 `FindFirstStreamW` stream enumeration; `storage/desktop_ini.rs` handles `BackgroundImage=`/`BackgroundOpacity=` while `platform/windows/desktop_ini_service.rs` (`IconResource`/`LocalizedResourceName`) is unwired from `app_navigation.rs`.
- [~] **Lifecycle & Utility Services (`src/core/{ipc,tray_service,startup_service,launcher_service,crash_reporter}.rs`, `src/core/perf/{benchmarks,parallel_batch,tracing_spans}.rs`):**
  - *Current state*: Built and tested as standalone modules in `src/core/` (note `mmap_preview.rs` IS wired into `preview_service.rs` and `folder_size.rs` IS wired into `app_navigation.rs`/`app.rs`), but `main.rs` does not yet wire single-instance IPC, system tray persistence, startup registration, or launcher hooks.

### 2.2 Unwired Windows Platform Services (`src/platform/windows/*.rs`)
- [~] **OS Toast Notifications, ShellNew Templates & Explorer Integration (`toast_service.rs`, `shell_new_service.rs`, `default_file_manager_service.rs`, `format_drive_service.rs`, `bitlocker_service.rs`, `mtp_device_service.rs`):**
  - *Current state*: Standalone modules with unit tests (and `RunAsService`, `WallpaperService`, `TaskbarProgressService` already wired), not yet connected to OS toast triggers on background completion, dynamic `ShellNew` menu generation, drive format/BitLocker prompts, or MTP device browsing. Note `JumpListService`, `QuickAccessService`, and `RecentItemsService` also remain standalone (`main_view_home.rs` renders live `AppConfig` pinned/recent paths + `KnownFolders`).

### 2.3 Partial UI Components & Localization
- [~] **Localization Strings (`src/localization/localization.rs`, `locales/{en,es,fr}/messages.ftl`):**
  - *Current state*: `LocalizationManager` loads real `FluentBundle`s from `locales/{en,es,fr}/messages.ftl` and formats keys via `.t()`, but UI components still hardcode English strings rather than calling `.t()`.
- [~] **Standalone / Duplicate UI Helpers (`background_warmup.rs`, `breadcrumb_bar.rs`, `empty_states.rs`, `quick_jump_dialog.rs`, `relative_date_formatter.rs`, `tab_interactions.rs`, `rich_preview.rs`, `shell_preview_service.rs`):**
  - *Current state*: Standalone modules/tests alongside active inline implementations in `navigation_bar.rs`, `tab_bar.rs`, `main_view.rs`, and `main_view_preview.rs`; `bounded_image_cache.rs` evicts LRU entries cleanly on `precache_images` while viewport rendering uses GPUI image decoding directly.

---

## 3. Missing Features Compared to `Files-community` (`[ ]`)

- [ ] **Cross-Pane File Drag-and-Drop:** Dragging items directly between `Primary` and `Secondary` panes in Dual-Pane mode.
- [ ] **Native Windows `IFileOperation` COM Engine:** Delegating copy/move/delete/rename to `IFileOperation` for UAC elevation prompts and native Explorer undo history integration.
- [ ] **Full Interactive Git Workflow UI:** Branch switcher popup on clicking `#status-git-branch`, `AddBranchDialog`, `Fetch`/`Pull`/`Push`/`Sync` controls, and `GitHubLoginDialog` OAuth flow.
- [ ] **Windows Search Indexer Integration (`Windows.Storage.Search` / OLE DB):** Sub-second OS index queries before falling back to `jwalk` directory walking.
- [ ] **Cloud Storage Sync Status & Actions (`CloudFilterService`):** Live per-file hydration badges and "Always keep on this device" / "Free up space" verbs.
- [ ] **Remote Network Protocols (FTP / SFTP / WebDAV / S3):** Mounting and browsing remote shares inside tabs via `StorageService`.
- [ ] **Details View Column Drag-Reorder & Native Win11 Snap Layouts (`HTMAXBUTTON`):** Dragging column headers to reorder columns in `Details` view, and returning `HTMAXBUTTON` in `WM_NCHITTEST` for native Windows 11 Snap Layouts popup on maximize hover.
