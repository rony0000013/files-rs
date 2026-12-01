# Files-Rust (`files-rs`)

A fast, memory-efficient, cross-platform file explorer written in **Rust (2024 Edition)** and powered by Zed's GPU-accelerated **[GPUI](https://github.com/zed-industries/zed)** UI framework, inspired by [Files (`Files-community`)](https://github.com/files-community/Files).

Designed for **120+ FPS / 144 Hz** frame pacing (`< 6.94 ms` frame time), **`< 60–80 MB`** standard working set (`< 120 MB` at 50,000+ items), **`< 80 ms`** cold startup, and pixel-accurate **Windows 11 Fluent Design** while keeping core file browsing, views, previews, and operations portable across **Windows, macOS, and Linux**.

---

## Key Features

### Views & Viewport Virtualization
- **Six File Layouts**: `Details`, `List`, `Grid`, `Cards`, `Columns` (Miller columns), and `Tree` views.
- **Strict $O(\text{viewport})$ Rendering**: Flat views virtualize via GPUI's `uniform_list`, and variable-height grouped views use a custom windowed virtualizer (`render_virtualized_grouped_list`).
- **Natural Sorting & Per-Folder Preferences**: Natural filename comparison (`natural_cmp`), configurable default sort/group settings, and isolated per-folder view/sort/group persistence.
- **Smooth Single-Clock Physics & Lasso Selection**: Display-refresh-rate spring scrolling (`BouncyScrollState`), FLIP reflow animations, and live rubber-band marquee selection with edge auto-scrolling.

### Tabs & Dual-Pane Workspace
- **Browser-Style Reorderable Tabs**: Drag-to-reorder, pinned tabs, curved WinUI 3 bottom fillets, distinct active/hover/background states, tab hover preview cards, and session restore.
- **Instant Stale-While-Revalidate Tab Switching**: Bounded 24-directory LRU snapshot cache (`dir_snapshot_cache`, up to 10k items/dir) renders cached tabs in `< 0.5 ms` even when the target folder lives on a spun-down HDD, while background revalidation skips redundant re-sorts if unchanged.
- **Per-Tab Split-Pane Mode**: Horizontal or vertical dual panes bound per tab, `Primary / Secondary` tab titles, independent navigation per pane, and synchronized Details/Preview pane tracking whichever pane is focused.

### Sidebar, Cloud Drives & WSL Integration
- **Full Sidebar Reordering & State Persistence**: Reorder sections and all section items (including Pinned, Recycle Bin, Drives, Cloud Drives, Network, WSL, and Tags) and persist collapsed/expanded tree states across restarts.
- **Windows Explorer Quick Access Import**: Automatically imports custom Explorer Quick Access pinned folders via `System.Home.IsPinned`.
- **Drives & Cloud Virtual Drives**: Drive hover tooltips with capacity progress bars, live drive usage updates on Home, and cloud drive support (e.g. Google Drive, OneDrive) with sync-state icon overlays.
- **WSL Distro Management**: Major Linux distro icons (Ubuntu, Debian, Kali, Fedora, Arch, Alpine, openSUSE, Manjaro, Mint, NixOS, CentOS, AlmaLinux, Rocky, Oracle, Gentoo, Void, Pengwin), monochrome styling for stopped distros, inline Start/Stop controls, and direct `\\wsl.localhost\` / `\\wsl$\` browsing.

### Non-Blocking Preview Pane & Peek Mode
- **Progressive Multi-Page PDF Preview**: Renders Page 1 immediately and streams remaining pages incrementally in the background via `pdfium-render` without blocking the UI thread.
- **Broad Format Support**:
  - **Images & Vectors**: PNG, JPEG, WebP, GIF, BMP, ICO, TIFF, TGA, DDS, HDR, HEIC/HEIF (Windows WIC), and SVG/SVGZ (`resvg` + `tiny-skia`).
  - **Office & Documents**: DOCX, XLSX (interactive scrollable table), PPTX (rendered slides), ODT, ODS, ODP, EPUB, Markdown, HTML, RTF, and CSV/TSV tables.
  - **Code & Configs**: 70+ programming, shell, markup, and config formats with coalesced syntax highlighting.
  - **Media, Archives & Inspection**: Audio/Video playback & metadata (Windows Media Foundation + `rodio`), Archive contents (`zip`, `7z`, `rar`, `tar`, `gz`, `bz2`, `xz`, `zst`), SQLite schema inspection, Font previews, and Binary PE/ELF/WASM Hex Inspector.
- **Spacebar Peek Mode**: Content-first quick-preview modal with **Fullscreen** toggle and a standalone draggable **External Window** (`PeekWindow`).

### Appearance, Themes & Render Backends
- **Backdrop Materials**: **Mica Alt**, **Mica**, **Acrylic**, and **None (Solid)** with adjustable **Backdrop tint opacity** (`0%–100%`).
- **Themes & Custom Color Pickers**: `Default (System)`, `Dark`, `Light`, and `High Contrast` themes, 7 built-in presets + **Custom** swatches for **Accent color**, **Window surface**, **Sidebar tint**, and **Card border contrast**.
- **Typography**: Dynamic picker enumerating all **installed system fonts** alongside quick presets and adjustable UI font size.
- **Configurable Render Backend**: Select between automatic, CPU, integrated GPU (iGPU), or dedicated GPU (dGPU) rendering.

### Storage Engine & File Operations
- **Zero Main-Thread Blocking**: Cooperative cancellation (`CancelGuard`) aborts stale loads during rapid navigation; lexical zero-syscall archive path detection (`has_archive_ancestor`), single-pass Windows `WIN32_FIND_DATAW` Phase 1 metadata loading, background SQLite tag loading, async drive enumeration, and 250 ms debounced file-watcher refreshes keep the UI thread free of disk/COM stalls.
- **Persistent Folder-Size Cache**: Normalized background drive/folder-size index cache reused across restarts (`jwalk` + `rayon`).
- **Git, Tags & Shell Interop**: Single-pass `git2` repository status & branch detection, SQLite-backed file tags (`tags.db`), bulk rename, conflict resolution, undo/redo, archive compression/extraction, and in-app or standalone OS **Properties** dialogs.

---

## Project Structure

```text
files-rs/
├── assets/                 # App icons, Fluent PNGs, and bundled WSL distro icons
├── docs/
│   ├── specs/              # Architecture audit, core engine, GPUI plan, testing specs
│   ├── tasks/              # Active engineering execution plan
│   └── benchmarks/         # FPS & memory telemetry harness docs
├── src/
│   ├── main.rs             # Binary entry point (`files-gpui`)
│   ├── lib.rs              # Library root
│   ├── app*.rs             # AppWindow state, actions, rendering, and event loop
│   ├── wallpaper_mica.rs   # Blurred wallpaper Mica/Acrylic compositing
│   ├── config/             # AppConfig, SettingsModel, per-folder preferences
│   ├── core/               # Action registry, navigation, tabs, tags, transfer, undo/redo, git
│   ├── domain/             # FileItem metadata, natural sort, domain types
│   ├── localization/       # Fluent (`ftl`) localization resources
│   ├── platform/           # OS integrations (`windows/` Win32/COM/Shell/WSL/WIC/MF)
│   ├── storage/            # Folder size cache, preview extractors, archive service, ADS
│   └── ui/
│       ├── components/     # Sidebar, TabBar, NavigationBar, Toolbar, Dialogs, Peek/Properties windows
│       ├── dialog_services/# Custom Properties & dialog state machines
│       ├── views/          # Details, List, Grid, Cards, Columns, Home, Settings, Preview/Peek
│       └── constants.rs    # Fluent Design tokens & live ThemePalette
└── Cargo.toml
```

---

## Tech Stack

- **UI & Rendering**: `gpui` (upstream Zed `0f009536`), `resvg = "0.49"`, `raw-window-handle = "0.6"`
- **Concurrency & Traversal**: `tokio = "1.54"`, `rayon = "1.12"`, `jwalk = "0.9.0"`, `notify = "9.0.0"`
- **Storage, Git & Caching**: `rusqlite = "0.43"` (bundled SQLite), `lru = "0.19"`, `git2 = "0.21.0"`
- **Previews & Media**: `pdfium-render = "0.9"`, `lopdf = "0.47"`, `betteroffice-{docx,xlsx,pptx} = "0.5"`, `image = "0.25"`, `rodio = "0.23"`, `rexif = "0.7.6"`, `id3 = "1.17.4"`
- **Windows Integration (`cfg(windows)`)**: `windows = "0.62"`, `windows-core = "0.62"`, `winreg = "0.56"`

---

## Building, Running & Testing

### Prerequisites
- **Rust toolchain** (supports Rust **2024 Edition**, `cargo` + `rustc`).
- *(Optional, Windows)* Place `pdfium.dll` in `thirdparty/pdfium/pdfium.dll` to enable PDF page rasterization (builds cleanly without it, with PDF page rasterization disabled).

### Common Commands

```powershell
# Type & borrow check all targets
cargo check --all-targets

# Run unit & integration test suite (stack size configured in .cargo/config.toml)
cargo test --lib

# Lint with zero warnings allowed
cargo clippy --all-targets -- -D warnings

# Run in release mode
cargo run --release

# Build optimized release binary -> target/release/files-gpui.exe
cargo build --release

# Run multi-category release performance benchmark suite
cargo test --release --lib core::perf::benchmarks::tests::bench_all_categories -- --nocapture
```

### Performance Telemetry

Set `FILES_RS_FPS=1` (or enable **Show FPS** in Settings) to display live frame time, FPS, and worst-frame telemetry for verifying `>120 FPS` (`< 6.94 ms`) pacing. See [`docs/benchmarks/PERF_AND_TELEMETRY.md`](docs/benchmarks/PERF_AND_TELEMETRY.md) for the full 8-category release benchmark results (`5.60 ms` single-pass 10k dir enum, `16.09 ms` 50k natural sort, `2.8 ns/frame` scroll spring physics).

---

## Documentation

- [`AGENTS.md`](AGENTS.md) — Agent guide, core build/verification commands, and specification index
- [`docs/specs/01_ARCHITECTURE_AUDIT.md`](docs/specs/01_ARCHITECTURE_AUDIT.md) — Architectural audit & Fluent Design tokens
- [`docs/specs/02_CORE_ENGINE_SPEC.md`](docs/specs/02_CORE_ENGINE_SPEC.md) — Core engine, `CancelGuard`, caches, and thumbnail pool
- [`docs/specs/03_GPUI_IMPLEMENTATION_PLAN.md`](docs/specs/03_GPUI_IMPLEMENTATION_PLAN.md) — GPUI frontend & virtualization architecture
- [`docs/specs/04_TESTING_AND_CROSS_PLATFORM_SPEC.md`](docs/specs/04_TESTING_AND_CROSS_PLATFORM_SPEC.md) — Cross-platform `#[cfg(windows)]` rules & test plan
- [`docs/benchmarks/PERF_AND_TELEMETRY.md`](docs/benchmarks/PERF_AND_TELEMETRY.md) — Performance benchmark & telemetry guide
