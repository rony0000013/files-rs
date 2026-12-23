# Execution Plan & Active Engineering Backlog (`files-rs`)

**Toolchain Baseline:** GPUI `0.3.0` (`gpui_platform = "0.3.0"`), Rust `2024` Edition, workspace `files-rs` + `crates/files-core`  
**Verification Gates (per `AGENTS.md`):**
- `cargo check --workspace --all-targets`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace --lib` (uses `RUST_MIN_STACK = "8388608"` configured in `.cargo/config.toml`)
- `cargo build --release`

---

## 1. Active High-Priority Tasks

### Task 1 — Wire `DebouncedFileWatcher` into `AppWindow::start_file_watcher_for` — COMPLETED (`2026-12`)
- **Resolved:** Added `new_on_handle` (preserving `EventKind`) in `crates/files-core/src/debounced_file_watcher.rs` and wired into `src/app/watchers_scroll.rs` / `src/app_state.rs` with 50 ms coalescing on `io_handle()`. Also completed UAC folder icon fallback, OS-optimal copy + `runas` UAC fallback, Win32 Restart Manager (`FileLockService`), Win32 `FindFirstStreamW` (`AdsService`), Win32 `HWND_TOPMOST` `CompactOverlay` PiP, and `rexif` EXIF mapping.

### Task 2 — Wire `ConflictResolutionService` & Interactive `DialogType::Conflict` into Transfers
- **Problem:** `crates/files-core/src/conflict_resolution.rs` and UI status cards exist, while `src/core/transfer.rs` still handles collisions non-interactively without prompting `Replace` / `Skip` / `Rename` / `Apply to all`.
- **Scope (`src/core/transfer.rs`, `crates/files-core/src/conflict_resolution.rs`, `src/app_actions/`, `src/ui/components/status_center.rs`):**
  - Detect source/dest conflicts per item in copy/move jobs, suspend job progress on user prompt when interactive mode is active, and resume using the selected `Resolution`.
- **Verification:** `cargo test -p files-core --lib conflict_resolution` + multi-file collision tests in temporary directories.

### Task 3 — Fix Broken / Static UI Dialogs & `StatusBar` Git Popover — COMPLETED (`2026-12`)
- **Resolved:** `DialogType::BulkRename` wired to live `TextInputState` + `Regex` + live preview + `BulkRenameAction` undo; dead `DialogType::CommandPalette` removed and routed to live Omnibar `>`; `StatusBar` Git displays real `ahead/behind` counts and opens a branch-checkout + `Fetch`/`Pull`/`Push` popover.

### Task 4 — Complete Spec 05 GGUF/ONNX Inference Runtimes — COMPLETED (`2026-12`)
- **Resolved:** `Settings → Advanced` has the expandable Spec 05 panel (`xray_enabled`, folder allowlist, `"Index Now"` Tier 1 FTS5 indexer); `~` Omnibar search runs off-thread; `Cargo.toml` defines `semantic-gguf` / `semantic-onnx` features (`default = []`); `src/core/xray_runtime.rs` implements `LlamaServerEmbedder`, `LlamaServerReranker`, `OnnxSidecarFaceDetector`, `OnnxSidecarFaceEmbedder`, and `SherpaOnnxAsrDiarizer` over shared zero-dep local HTTP JSON transport.

### Task 5 — Async `UndoableAction` + `BulkRenameAction` & Cross-Pane Drag-and-Drop
- **Problem:**
  - `UndoRedoManager` (`src/core/undo_redo.rs`) still uses synchronous `std::fs` in `UndoableAction::undo`/`redo` and lacks `BulkRenameAction`.
  - Dual-Pane mode does not yet support dragging items directly between `Primary` and `Secondary` panes.
- **Scope (`src/core/undo_redo.rs`, `src/app/`, `src/app_render.rs`):**
  - Record reversible bulk-rename batches into `UndoRedoManager`, migrate undo/redo file ops to `tokio::fs`, and enable cross-pane drag-and-drop copy/move.

### Task 6 — Post-`2026-12` 50k-File Scroll Telemetry Re-Run
- **Scope (`docs/benchmarks/PERF_AND_TELEMETRY.md`):**
  - Re-run the `release` build (`cargo build --release`) with `FILES_RS_FPS=1` across the 50,000-file fixture (`Details`, `Grid`, `Columns`, grouped & flat) and verify steady RAM (`< 120 MB`), median scroll FPS (`>= 120 FPS`), and elimination of the older `2026-10-15` `25.2 s` hitch.

### Task 7 — `windows` / `windows-core` `0.62 -> 0.101.0` Migration — COMPLETED (`2026-12`)
- **Branch:** `chore/windows-0.101-migration`
- **Resolved:** Upgraded `windows` and `windows-core` to `0.101` in `Cargo.toml` and `crates/files-core/Cargo.toml` (and removed unused `walkdir` from `crates/files-core/Cargo.toml`). Fixed 3 API/feature diffs: added `Win32_System_LibraryLoader` feature, explicit `Send + Sync` on `DraggableShellDataObject` (`shell.rs`), and `desc.IncursSeekPenalty != 0` (`drive_service.rs`). Zero-warning `cargo check`, `cargo clippy -- -D warnings`, and `1,282` passing tests (`0` failed, `25` ignored).

---

## 2. Historical Archive — Completed & Superseded Milestones (`HERMES-NEXT-01..04`)

> **Warning:** All four steps from the original `2026-10` execution plan (formerly pinned to `877620e`) have already landed and been further evolved in later commits. **Do not re-apply their legacy code snippets**, which would revert stepped Grid View tiles, smooth exponential target scrolling, and Unibody translucent Mica layering.

- **`HERMES-NEXT-01` (Grid View Column Clamping & Proportions) — COMPLETED & SUPERSEDED:** Column limit was raised `.clamp(1, 32)` and subsequently evolved into `Files-community` `GridViewSizeKind` stepped tile sizes (`80px..300px` in `20px` increments) in `src/ui/views/grid_view.rs`.
- **`HERMES-NEXT-02` (Bouncy Scroll Single-Clock Physics) — COMPLETED & SUPERSEDED:** Competing `8ms` timer removed; `SPRING_STIFFNESS = 220.0`, `SPRING_DAMPING = 32.0`, `RUBBER_BAND_RESISTANCE = 30.0`, `MAX_OVERSCROLL = 48.0`, and zero-crossing clamps landed, then upgraded with WinUI 3 exponential `target_offset` smoothing (`SMOOTH_SCROLL_SPEED = 24.0`) in `src/ui/components/bouncy_scroll.rs`.
- **`HERMES-NEXT-03` (Sidebar, Toolbar & Active Tab Visual Parity) — COMPLETED & EVOLVED:** Compact sidebar rows (`SECTION_HEADER_HEIGHT`, chevrons, colored icons), toolbar `[ + New ⌄ ]` / `Sort` / `View` / `Preview` chrome, and seamless active tab blending into translucent Unibody Mica surfaces (`BG_UNIBODY_LAYER_RGBA`) are all implemented.
- **`HERMES-NEXT-04` (Viewport-Bounded Phase 3 Extraction) — COMPLETED:** `load_icons` + `refresh_icons_for_viewport` bound Phase 3 icon work to `viewport_item_indices` + 48-item trickle fill via persistent `StaThumbnailPool` and `(size, mtime)` disk PNG keys, cutting steady 50k RAM from `812 MB` down to `~120 MB` (`docs/benchmarks/PERF_AND_TELEMETRY.md`).
- **Workspace Split & Monolith Decomposition (former Task 3) — COMPLETED:** Headless core modules moved to `crates/files-core/`; `src/app.rs`, `src/app_actions.rs`, `src/ui/components/dialogs.rs`, and `src/ui/components/dialogs_settings.rs` decomposed into focused submodules under `src/app/`, `src/app_actions/`, `src/ui/components/dialogs/`, and `src/ui/components/dialogs_settings/`.
