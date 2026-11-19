# Execution Plan & Active Engineering Backlog (`files-rs`)

**Toolchain Baseline:** GPUI `0.2.2`, Rust `2024` Edition (`rustc 1.100.0`)  
**Verification Gates (per `AGENTS.md`):**
- `cargo check --all-targets`
- `cargo clippy --all-targets -- -D warnings`
- `cargo test --lib` (uses `RUST_MIN_STACK = "8388608"` configured in `.cargo/config.toml`)
- `cargo build --release`

---

## 1. Active High-Priority Tasks

### Task 1 — Wire `DebouncedFileWatcher` into `AppWindow::start_file_watcher_for`
- **Problem:** `src/core/debounced_file_watcher.rs` implements and unit-tests configurable quiet-window coalescing, but `src/app.rs` (`start_file_watcher_for`) currently spawns a raw `notify::RecommendedWatcher` directly.
- **Scope (`src/app.rs`, `src/core/debounced_file_watcher.rs`):**
  - Route directory watching in `AppWindow::start_file_watcher_for` through `DebouncedFileWatcher::new(Duration::from_millis(50))` (with bounded max-wait coalescing during continuous writes like `cargo build` or `npm install`), preserving `FileEvent::{Created, Removed, Modified, Renamed}` semantics.
- **Verification:** `cargo test --lib core::debounced_file_watcher` and manual file create/rename/delete check in a watched folder.

### Task 2 — Wire `ConflictResolutionService` & Interactive `DialogType::Conflict` into Transfers
- **Problem:** `src/core/conflict_resolution.rs` and UI status cards exist, while `src/core/transfer.rs` still handles collisions non-interactively without prompting `Replace` / `Skip` / `Rename` / `Apply to all`.
- **Scope (`src/core/transfer.rs`, `src/core/conflict_resolution.rs`, `src/app_actions.rs`, `src/ui/components/status_center.rs`):**
  - Detect source/dest conflicts per item in copy/move jobs, suspend job progress on user prompt when interactive mode is active, and resume using the selected `Resolution`.
- **Verification:** `cargo test --lib core::conflict_resolution` + multi-file collision tests in temporary directories.

### Task 3 — Decompose `src/app.rs` & `src/app_actions.rs`
- **Problem:** `src/app.rs` (9,098 lines) and `src/app_actions.rs` (5,963 lines) concentrate lifecycle, key/mouse handlers, drag-drop, watchers, preview loading, recycle-bin workflows, and command dispatch in two oversized files.
- **Scope (`src/app/` or `src/app_*.rs` submodules):**
  - Split `dispatch_action` and helpers into focused modules (`app_drag_drop.rs`, `app_watchers.rs`, `app_actions_file.rs`, `app_actions_nav.rs`, `app_actions_tab.rs`, `app_actions_view.rs`) with zero behavioral changes.
- **Verification:** `cargo check --all-targets`, `cargo clippy --all-targets -- -D warnings`, `cargo test --lib`.

### Task 4 — Async `UndoableAction` + `BulkRenameAction` & Unified Cache Lookup
- **Problem:**
  - `UndoRedoManager` (`src/core/undo_redo.rs`) already supports `CreateItemAction`, `CopyFilesAction`, `MoveFilesAction`, `DeleteToTrashAction`, and `pop_undo_action`/`pop_redo_action`, but the `UndoableAction::undo`/`redo` trait methods themselves still invoke synchronous `std::fs` and `BulkRenameAction` is missing.
  - `AppState::icon_cache` (`8,192` LRU) and `AppState::thumbnail_cache` (`4,096` LRU) remain two separate bounded caches rather than a unified lookup service.
- **Scope (`src/core/undo_redo.rs`, `src/domain/thumbnail_cache.rs`, `src/app_state.rs`, `src/app_actions.rs`):**
  - Record reversible bulk-rename batches into `UndoRedoManager`, migrate undo/redo file ops to `tokio::fs`, and unify icon/thumbnail cache keying and eviction.

### Task 5 — Cross-Pane Drag-and-Drop & StatusBar Git Actions
- **Scope (`src/app.rs`, `src/app_render.rs`, `src/ui/components/status_bar.rs`):**
  - Allow dragging items directly between `Primary` and `Secondary` panes in Dual-Pane mode, and wire interactive Git `Fetch` / `Pull` / `Push` / branch-switch popover on `#status-git-branch` click.

### Task 6 — Post-`2026-11` 50k-File Scroll Telemetry Re-Run
- **Scope (`docs/benchmarks/PERF_AND_TELEMETRY.md`):**
  - Re-run the `release` build (`cargo build --release`) with `FILES_RS_FPS=1` across the 50,000-file fixture (`Details`, `Grid`, `Columns`, grouped & flat) and verify steady RAM (`< 120 MB`), median scroll FPS (`>= 120 FPS`), and elimination of the older `2026-10-15` `25.2 s` hitch.

---

## 2. Historical Archive — Completed & Superseded Milestones (`HERMES-NEXT-01..04`)

> **Warning:** All four steps from the original `2026-10` execution plan (formerly pinned to `877620e`) have already landed and been further evolved in later commits. **Do not re-apply their legacy code snippets**, which would revert stepped Grid View tiles, smooth exponential target scrolling, and Unibody translucent Mica layering.

- **`HERMES-NEXT-01` (Grid View Column Clamping & Proportions) — COMPLETED & SUPERSEDED:** Column limit was raised `.clamp(1, 32)` and subsequently evolved into `Files-community` `GridViewSizeKind` stepped tile sizes (`80px..300px` in `20px` increments) in `src/ui/views/grid_view.rs`.
- **`HERMES-NEXT-02` (Bouncy Scroll Single-Clock Physics) — COMPLETED & SUPERSEDED:** Competing `8ms` timer removed; `SPRING_STIFFNESS = 220.0`, `SPRING_DAMPING = 32.0`, `RUBBER_BAND_RESISTANCE = 30.0`, `MAX_OVERSCROLL = 48.0`, and zero-crossing clamps landed, then upgraded with WinUI 3 exponential `target_offset` smoothing (`SMOOTH_SCROLL_SPEED = 24.0`) in `src/ui/components/bouncy_scroll.rs`.
- **`HERMES-NEXT-03` (Sidebar, Toolbar & Active Tab Visual Parity) — COMPLETED & EVOLVED:** Compact sidebar rows (`SECTION_HEADER_HEIGHT`, chevrons, colored icons), toolbar `[ + New ⌄ ]` / `Sort` / `View` / `Preview` chrome, and seamless active tab blending into translucent Unibody Mica surfaces (`BG_UNIBODY_LAYER_RGBA`) are all implemented.
- **`HERMES-NEXT-04` (Viewport-Bounded Phase 3 Extraction) — COMPLETED:** `load_icons` + `refresh_icons_for_viewport` bound Phase 3 icon work to `viewport_item_indices` + 48-item trickle fill via persistent `StaThumbnailPool` and `(size, mtime)` disk PNG keys, cutting steady 50k RAM from `812 MB` down to `~120 MB` (`docs/benchmarks/PERF_AND_TELEMETRY.md`).
