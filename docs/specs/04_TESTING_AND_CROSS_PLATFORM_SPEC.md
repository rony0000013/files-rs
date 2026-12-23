# 04 — Testing Strategy, Performance Benchmarks & Cross-Platform Architecture (`files-rs`)

> **Note:** Per project roadmap, any alternative frontend port (e.g., Slint) is deferred until after the GPUI implementation and core engine reach full completion.

---

## 1. Cross-Platform Architecture (`Windows`, `macOS`, `Linux`)

### 1.1 Dependency Target Gating (`Cargo.toml`)
To ensure `cargo check`, `cargo test`, and `cargo build --release` succeed cleanly on Windows, macOS, and Linux:
- **Cross-Platform Core & UI (`[dependencies]`):** `gpui = "0.3.0"`, `gpui_platform = "0.3.0"`, `raw-window-handle = "0.6"`, `tokio = "1.55"`, `rayon = "1.12"`, `walkdir = "3.1.1"`, `notify = "9.0.1"`, `parking_lot = "0.13"`, `rusqlite = "0.44"`, `lru = "0.19"`, `serde`, `image = "0.25"`, `memmap2 = "0.9"`, `nucleo = "0.5.0"`, archive codecs (`zip = "9.10.1"`, `sevenz-rust2 = "0.30"`, `flate2`, `bzip2`, `zstd`, `lzma-rust2 = "0.27"`), hashing/optim (`sha2 = "0.11"`, `md-5 = "0.11"`, `blake3`, `oxipng = "10"`), preview/media (`lopdf = "0.48"`, `pdf-render = "2.0.2"`, `pdfium-render = "0.9"` [optional], `rodio = "0.23"`, `betteroffice-{docx,xlsx,pptx} = "0.5"`, `quick-xml = "0.43"`, `resvg = "0.49"`, `lucide-rs`), metadata (`rexif`, `id3 = "1.17.6"`), `git2 = "0.22.0"`, `trash = "5.4.2"`, `sentry = "0.49"` [optional].
- **Windows-Only Dependencies (`[target.'cfg(windows)'.dependencies]`):**
  - `windows = { version = "0.101", features = [...] }`
  - `windows-core = "0.101"`
  - `winreg = "0.56"`

### 1.2 Cross-Platform Module Rules for Agents
1. **Never Gate Core UI Components Behind `#[cfg(windows)]`:**
   - `SidebarView`, `SidebarSplitter`, `NavigationBarView`, `TabBarView`, `ToolbarView`, `StatusBarView`, and all 6 view modes (`details_view`, `list_view` [`List`/`Cards`], `grid_view`, `columns_view`, `Tree` inside `details_view`, and `main_view_home`) must render on all platforms.
2. **Always Provide `#[cfg(not(windows))]` Fallbacks for Platform Services & Examples:**
   - **File Open (`src/app_navigation.rs`):** Windows `ShellExecuteW`, macOS `open`, Linux/Unix `xdg-open`.
   - **Known Folders (`src/core/path_util.rs` & `src/ui/views/main_view_home.rs`):** Windows `SHGetKnownFolderPath`; macOS/Linux `dirs` / `directories::UserDirs`.
   - **Thumbnail Extraction (`src/platform/windows/thumbnail_service.rs`):** Windows `IShellItemImageFactory` + `SHGetImageList(SHIL_JUMBO)` via `StaThumbnailPool`; macOS/Linux `image::open` + `FilterType::Lanczos3` with extension-colored BGRA fallback.
   - **Hidden File Detection (`src/app_navigation.rs`, `src/storage/storage.rs`):** Dotfile prefix on all platforms; additionally `FILE_ATTRIBUTE_HIDDEN` / `FILE_ATTRIBUTE_SYSTEM` on Windows.

---

## 2. Audit of Test Quality & Safety Hygiene

### 2.1 Behavioral & Safety Standards
1. **Test Safety Under `cargo test --lib`:** Unit tests must never mutate user OS state (Registry, Desktop Wallpaper, Recycle Bin) or spawn blocking GUI dialogs (`format.com` / SMB `net view`). Functions such as `FormatDriveService::open_format_dialog`/`quick_format` and `NetworkLocationsService::enumerate_smb_shares` use clean `#[cfg(test)]` vs `#[cfg(not(test))]` separation.
2. **Production Hot-Path Coverage:**
   - **Algorithmic Complexity Guards:** `bench_natural_sort_50k_filenames_under_budget` ensures 50k natural sorts stay allocation-free (`< 150 ms` debug / `< 15 ms` release).
   - **Memory Ceiling Guards:** LRU eviction tests (`ThumbnailCache`, `AppState::icon_cache`) prove stale entries evict deterministically without unbounded growth.
   - **Single-Pass I/O Verification:** `GitService::get_directory_statuses` tests verify a single repository scan on a temporary Git repo.
   - **Physics Convergence Guards:** `BouncyScrollState` tests verify smooth target interpolation (`target_offset`) doesn't double-apply scroll deltas, idle views with `content <= viewport` don't bounce, and overscroll springs settle cleanly to `0.0`.

---

## 3. Production Unit & Performance Tests Implemented in `src/`

Currently `cargo test --workspace --lib` runs **1,305 tests** (**1,280 passed** = `136` in `files-core` + `1,144` in `files-rs`, **0 failed**, **25 ignored** hardware/interactive Windows Shell tests):

| Module | Test Name(s) | What It Verifies |
| :--- | :--- | :--- |
| `src/ui/views/helpers.rs` | `test_natural_cmp_numeric_ordering`, `test_natural_cmp_leading_zeros`, `test_format_system_time_epoch_and_none`, `bench_natural_sort_50k_filenames_under_budget` | Zero-allocation natural sort (`file2 < file10`), $O(1)$ civil-from-days timestamps, and 50k-item sort latency budget. |
| `src/core/perf/cancellable_load.rs` | `test_rapid_navigation_cancels_all_intermediate_tokens` | Confirms 100 rapid `CancelGuard::reset()` calls cancel all 99 superseded tokens while keeping only the latest active. |
| `src/domain/git_service.rs` | `test_get_directory_statuses_batch` | Single-pass `GitService::get_directory_statuses` status detection in a temporary Git repository. |
| `src/domain/thumbnail_cache.rs` | `test_thumbnail_cache_new_and_bounded_capacity`, `test_thumbnail_cache_lru_eviction`, `test_sanitize_path_collision_free` | `4,096` cap, LRU eviction (`N + 1` insertions), and hash-disambiguated disk cache keys. |
| `src/app_state.rs` | `test_icon_cache_lru_cap_bounds_session_growth` | Verifies `AppState::icon_cache` (`MAX_ICON_CACHE_ENTRIES = 8_192`) evicts oldest entries cleanly. |
| `src/ui/components/bouncy_scroll.rs` | `test_fluent_cubic_bezier_curves`, `test_spring_settles_without_overshoot_explosion`, `test_smooth_target_interpolation_no_double_scroll`, `test_no_scroll_when_content_fits_viewport` | WinUI 3 cubic-bezier easing, critically-damped overscroll settle, smooth target interpolation, and no-op scroll when content fits viewport. |
| `src/ui/components/status_bar.rs` | `test_status_bar_format_size`, `test_status_bar_state_sync` | Byte-size formatting and status bar reset on navigation. |
| `src/ui/views/main_view_selection.rs` | `view_layout_tests::*` (5 tests) | Verifies layout dimensions across `Details`, `List`, `Cards`, `Grid`, and `Columns`. |

---

## 4. Remaining Testing Gaps & Next Targets

1. **Undo/Redo Round-Trips (`src/core/undo_redo.rs`):** End-to-end temporary-directory round-trip tests for `CopyFilesAction`, `MoveFilesAction`, `DeleteToTrashAction`, and `BulkRenameAction` once added.
2. **Multi-Format Archive Browsing & Extraction (`src/storage/archive_service.rs`):** Expand encrypted/nested archive boundary and virtual path parsing (`split_archive_path`) tests across `.zip`, `.7z`, `.tar.*`, `.zst`.
3. **Multiline `TextInput` Editing & History (`src/ui/components/text_input.rs`):** Unit tests covering AltGr (`ctrl && !alt`) keystrokes, multiline indent/outdent delta tracking, and undo/redo cursor restoration.
4. **Grouped Virtualization Slicing (`src/ui/views/main_view_grouped.rs`):** Deterministic unit tests for `render_virtualized_grouped_list` binary-search index ranges and spacer heights on heterogeneous 50k-item grouped datasets.
