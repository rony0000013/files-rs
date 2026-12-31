# Files-Rust (`files-rs`)

[![CI](https://github.com/rony0000013/files-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/rony0000013/files-rs/actions/workflows/ci.yml)
[![Release](https://github.com/rony0000013/files-rs/actions/workflows/release.yml/badge.svg)](https://github.com/rony0000013/files-rs/actions/workflows/release.yml)
![Rust 2024](https://img.shields.io/badge/Rust-2024%20Edition-orange?logo=rust)
![GPUI 0.3.0](https://img.shields.io/badge/UI-GPUI%200.3.0-blue)
![Platforms](https://img.shields.io/badge/Platforms-Windows%20%7C%20macOS%20%7C%20Linux-lightgrey)

A fast, memory-efficient, cross-platform file explorer written in **Rust (2024 Edition)** and powered by Zed's GPU-accelerated **[GPUI](https://github.com/zed-industries/zed)** UI framework, inspired by [Files (`Files-community`)](https://github.com/files-community/Files).

### Performance Targets
| Metric | Target |
| :--- | :--- |
| Frame Pacing | **120+ FPS / 144 Hz** (`< 6.94 ms` frame time) |
| Idle / Standard RAM | **`< 60–80 MB`** working set |
| 50,000+ Item Folder RAM | **`< 120 MB`** (strictly bounded LRU caches + GPU texture eviction) |
| Cold Startup | **`< 80 ms`** |

---

## Platform Support & Current State

| Capability | Windows 11 (Primary) | macOS | Linux |
| :--- | :--- | :--- | :--- |
| **Core UI & All 6 Views** (`Details`, `List`, `Grid`, `Cards`, `Columns`, `Tree`) | ✅ Full | ✅ Portable GPUI | ✅ Portable GPUI |
| **Native Window Backdrop / Vibrancy** | ✅ Mica Alt, Mica, Acrylic + wallpaper compositing | 🟡 Transparent / Solid (native `NSVisualEffectView` planned) | 🟡 Transparent / Solid (Wayland/X11 blur planned) |
| **Thumbnails & File Icons** | ✅ Priority STA pool + in-process WIC + EXIF fast path + Shell COM | 🟡 `image` crate fallback (QuickLook planned) | 🟡 `image` crate + `ffmpegthumbnailer` fallback (Freedesktop/MIME planned) |
| **File Operations & Trash** | ✅ Full Win32/Shell + `trash` + undo/redo | ✅ `std::fs` + `trash` + undo/redo | ✅ `std::fs` + `trash` + undo/redo |
| **Open / Known Folders** | ✅ `ShellExecuteW` + `SHGetKnownFolderPath` + Quick Access | ✅ `open` + `dirs` | ✅ `xdg-open` + `dirs` |
| **Previews, Media & PDF** | ✅ WIC, MF video/audio, `rodio`, Office, `pdf-render` / optional `pdfium`, OCR | 🟡 Cross-platform decoders (`image`, `resvg`, `rodio`, Office, `pdf-render`) | 🟡 Cross-platform decoders (`image`, `resvg`, `rodio`, Office, `pdf-render`) |
| **WSL, Git, Tags & Terminal** | ✅ WSL distro controls, `git2`, SQLite `tags.db`, F4 PTY | ✅ `git2`, SQLite `tags.db`, F4 PTY | ✅ `git2`, SQLite `tags.db`, F4 PTY |
| **Packaging & CI Releases** | ✅ `.zip` (GitHub Actions) | ✅ `.dmg` + `.tar.gz` (GitHub Actions) | ✅ `.deb` + `.AppImage` script + `.tar.gz` (GitHub Actions) |

---

## Current Implemented Functionality

### Views & Viewport Virtualization
- **Six File Layouts**: `Details`, `List`, `Grid`, `Cards`, `Columns` (Miller columns), and `Tree` views.
- **Strict $O(\text{viewport})$ Rendering**: Flat views virtualize via GPUI's `uniform_list`; variable-height grouped views use a custom windowed virtualizer (`render_virtualized_grouped_list`).
- **Natural Sorting & Per-Folder Preferences**: Zero-allocation natural filename comparison (`natural_cmp`), configurable default sort/group settings, and isolated per-folder view/sort/group persistence.
- **Single-Clock Physics & Lasso Selection**: Display-refresh-rate spring scrolling (`BouncyScrollState`), FLIP reflow animations, and live rubber-band marquee selection with edge auto-scrolling.

### High-Speed Thumbnail Pipeline (Cold & Warm Paths)
- **Two-Tier Priority `StaThumbnailPool`**: High-priority visible viewport jobs always preempt low-priority off-screen trickle-fill across 8–16 persistent COM STA worker threads, with `viewport_thumb_gen` cancellation for rapid scrolling.
- **In-Process Windows WIC Fast Path**: Thread-local `IWICImagingFactory` (`extract_image_wic`) checks embedded EXIF thumbnails first (instant for camera JPEGs/HEICs) and scales via `WICBitmapInterpolationModeFant` without out-of-process Shell COM marshaling.
- **Zero Disk Round-Trip to First Paint**: Fresh BGRA buffers convert directly into `gpui::RenderImage` (no R/B swap) and seed `BoundedImageCache` via `insert_ready()`, while PNG encoding (`PngFilter::NoFilter`) and writes run off-thread via a bounded 2-thread `DiskThumbWriter`.
- **Single-Pass Extraction & Deduplication**: Eliminates duplicate `SHCreateItemFromParsingName` + `GetImage` calls, accepts aspect-preserving thumbnails (`>= 75%` on either axis) with no square transparent padding, deduplicates missing extension icon extractions (one STA job per extension), and uses zero-syscall in-memory `disk_thumb_index` and `ext_icon_cache` lookups.
- **Bounded Memory Ceilings**: Raw RGBA buffer LRU capped at `128` entries (`<= 32 MB`), path-level `ThumbnailCache` at `4,096` entries, `AppState::icon_cache` at `8,192` entries, and `BoundedImageCache` GPU textures dynamically scaled (`512–2,048` entries) with `cx.drop_image` eviction.
- **No Fallback Contention**: Direct full-resolution source-image fallbacks in `Grid` and `Cards` views are gated on Windows (`<= 32 KB`) so GPUI never competes with thumbnail generation by decoding multi-megabyte originals.

### Tabs, Dual-Pane & Sidebar
- **Browser-Style Reorderable Tabs**: Drag-to-reorder, pinned tabs, WinUI 3 bottom fillets, hover preview cards, and session restore.
- **Instant Stale-While-Revalidate Tab Switching**: Bounded 64-directory LRU snapshot cache renders cached tabs in `< 0.5 ms` while revalidating in the background.
- **Per-Tab Split-Pane Mode**: Horizontal or vertical dual panes bound per tab with independent navigation and synchronized Details/Preview tracking.
- **Sidebar Reordering, Quick Access, Cloud Drives & WSL**: Reorderable sections and items, Explorer Quick Access import (`System.Home.IsPinned`), drive hover capacity bars, cloud drive sync overlays, and WSL distro management (distro icons, Start/Stop controls, `\\wsl.localhost\` browsing).

### Non-Blocking Preview Pane & Peek Mode
- **Progressive Multi-Page PDF Preview**: Renders Page 1 immediately and streams remaining pages in the background (`pdf-render` pure-Rust fallback or optional `pdfium-render` feature).
- **Broad Format Support**: Images & vectors (PNG, JPEG, WebP, GIF, BMP, ICO, TIFF, TGA, DDS, HDR, HEIC/HEIF, JXL, SVG/SVGZ), Office & docs (DOCX, XLSX, PPTX, ODT, ODS, ODP, EPUB, Markdown, HTML, RTF, CSV/TSV), 70+ syntax-highlighted code formats, audio/video playback & metadata (Media Foundation + `rodio`), archives (`zip`, `7z`, `rar`, `tar`, `gz`, `bz2`, `xz`, `zst`), SQLite schemas, fonts, and binary PE/ELF/WASM hex inspection.
- **Spacebar Peek Mode**: Content-first quick-preview modal with Fullscreen toggle and standalone `PeekWindow`.

### Appearance, Themes & Render Backends
- **Backdrop Materials**: `Mica Alt`, `Mica`, `Acrylic`, and `None (Solid)` with adjustable backdrop tint opacity (`0%–100%`).
- **Themes & Custom Colors**: `Default (System)`, `Dark`, `Light`, and `High Contrast` themes with presets and custom pickers for accent color, window surface, sidebar tint, and card border contrast.
- **System Fonts & Render Backends**: Installed system font picker, adjustable UI font size, and selectable Auto / CPU / iGPU / dGPU render backend.

### Storage Engine, Power Tools & Terminal
- **Zero Main-Thread Blocking**: Cooperative cancellation (`CancelGuard`), zero-syscall lexical archive path checks, single-pass `WIN32_FIND_DATAW` enumeration, background SQLite tag loading, and debounced file-watcher refreshes.
- **Built-in Utilities**: Filee-style local tools & **Radial Dial** (`Ctrl+Shift+T` / `Ctrl+Drag`), **WizTree-style** Disk Usage Treemap, **Duplicate Finder** (size + dHash), **2-File Token Diff**, single-pass multi-digest **Hash Checker**, **Windows OCR**, **LanDrop** UDP peer scan UI, **F4** embedded PTY terminal, `--picker` native Open/Save/Folder dialog mode, and interactive **Settings → Actions** binding recorder.
- **Git, Tags & Shell Interop**: Single-pass `git2` status & branch detection, SQLite-backed file tags (`tags.db`), bulk rename, conflict resolution, undo/redo, archive compression/extraction, and in-app or OS Properties dialogs.
- **Semantic Search & IMDb X-Ray Foundation (`Spec 05`)**: Opt-in `semantic_db.rs` (SQLite + FTS5 + `memmap2` vector shards), `model_registry.rs`, `xray_runtime.rs`, and `xray_indexer.rs` wired to `~` Omnibar queries and video preview pills (concrete GGUF/ONNX inference runtimes pending).

---

## Detailed Future Roadmap

### Linux Full Native Functionality
- **Freedesktop & MIME Integration**: Native icon theme resolution (`hicolor`, `Adwaita`, `Breeze`, `Papirus`), `.desktop` file actions, and Freedesktop shared-MIME thumbnail cache (`~/.cache/thumbnails/`).
- **Rich Thumbnailers**: Built-in Poppler/PDF, `ffmpegthumbnailer`, and image EXIF thumbnailers running through the priority pool with async disk persistence.
- **XDG Desktop Portals & File Picker**: Native `org.freedesktop.portal.FileChooser`, trash/URI handling, and default app association via `gio` / `xdg-mime`.
- **GVFS / Remote Mounts**: Seamless browsing of SFTP, SMB, WebDAV, and MTP mounts exposed via GVFS/FUSE.
- **Wayland & X11 Polish**: Live GTK/KDE light-dark theme & accent color sync, compositor blur/vibrancy protocols, fractional DPI scaling polish, and Wayland drag-and-drop hardening.
- **Distribution**: Automated `.deb`, `.AppImage`, Flatpak manifest, and AUR (`files-rs-bin`) packages.

### macOS Full Native Functionality
- **QuickLook Integration**: Native `QLThumbnailGenerator` for crisp thumbnails across images, video, PDF, Office, and RAW formats, plus native Spacebar QuickLook parity.
- **AppKit Vibrancy & Window Chrome**: `NSVisualEffectView` sidebar/window vibrancy, native traffic-light titlebar integration, and live light/dark + accent color tracking.
- **Finder Interop**: Finder tags mapping to `tags.db`, Spotlight metadata search bridge, iCloud Drive status badges, and AirDrop/Share sheet integration.
- **Distribution**: Universal Apple Silicon + Intel (`.dmg` + code signing/notarization) and Homebrew Cask (`brew install --cask files-rs`).

### Core, Parity & Power-User Roadmap
- **Further Cold Thumbnail Wins**: Trigger `load_icons()` immediately after Phase 1 directory listing (before Phase 2 metadata enrichment completes) and use WIC `IWICBitmapSourceTransform` for DCT-domain downscaling of large JPEGs lacking EXIF thumbnails.
- **Navigation & Organization**: Expandable **Sidebar Folder Tree**, **Virtual Collections** (catalog/saved smart views), and full **Two-Way Folder Sync** UI.
- **`Files-community v4.4` Action Parity**: Smart extract (`DecompressArchiveHereSmart`), paste-into-selection, `GitInit`/`GitSync`, folder aliases (`@work`, `@docs`), dynamic/customizable Details columns (`ColumnCustomizationPage`), and context-menu cert/font/INF install actions.
- **AI & Media Depth**: Concrete opt-in local GGUF/ONNX inference runtimes and folder indexing UI for Semantic Search (DigUp) and IMDb X-Ray.
- **Ecosystem & Auto-Updates**: In-app release checker + updater consuming GitHub Releases checksums, plus optional plugin/hook extensions.

---

## Building, Testing & Packaging

### Prerequisites
- **Rust toolchain** (supports **Rust 2024 Edition**).
- **Linux (`ubuntu`/`debian`)**:
  ```bash
  sudo apt-get install -y \
    libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev libxcb-shape0-dev \
    libxcb-xfixes0-dev libvulkan-dev libwayland-dev libfontconfig1-dev \
    libssl-dev libasound2-dev pkg-config
  ```
- *(Optional, Windows)* Place `pdfium.dll` in `thirdparty/pdfium/pdfium.dll` and enable `--features pdfium` for Pdfium-based PDF rasterization (builds cleanly without it using `pdf-render`).

### Common Commands
```powershell
# Type & borrow check entire workspace
cargo check --workspace --all-targets

# Lint with zero warnings allowed
cargo clippy --workspace --all-targets -- -D warnings

# Run unit & integration test suite (stack size configured in .cargo/config.toml)
cargo test --workspace --lib

# Build & run optimized release binary
cargo build --release
cargo run --release

# Run release performance benchmark suite
cargo test --release --lib core::perf::benchmarks::tests::bench_all_categories -- --nocapture
```

### Packaging Local Distributions
```powershell
# Windows portable ZIP -> dist/files-rs-<version>-windows-x86_64.zip
./packaging/build-windows-zip.ps1 -Version 0.1.0
```
```bash
# macOS DMG -> dist/Files-<version>-macos.dmg
VERSION=0.1.0 ./packaging/build-macos-dmg.sh

# Linux DEB -> dist/files-rs_<version>_amd64.deb
VERSION=0.1.0 ./packaging/build-linux-deb.sh

# Linux AppDir / AppImage -> dist/Files-<version>-x86_64.AppImage
VERSION=0.1.0 ./packaging/build-linux-appimage.sh
```

### GitHub Actions CI & Automated Releases
- **CI ([`.github/workflows/ci.yml`](.github/workflows/ci.yml))**: Runs `cargo check`, `cargo clippy -- -D warnings`, and `cargo test --workspace --lib` on **Windows, macOS, and Linux** for every push and pull request.
- **Releases ([`.github/workflows/release.yml`](.github/workflows/release.yml))**:
  - Push a version tag to build, checksum (`SHA256SUMS.txt`), and publish a GitHub Release with Windows `.zip`, macOS `.dmg` + `.tar.gz`, and Linux `.deb` + `.tar.gz`:
    ```bash
    git tag v0.1.0
    git push origin v0.1.0
    ```
  - Or run **Actions → Release → Run workflow** (`workflow_dispatch`) to build artifacts for any version string without tagging.

### Performance Telemetry
Set `FILES_RS_FPS=1` (or enable **Show FPS** in Settings) to display live frame time, FPS, and worst-frame telemetry. See [`docs/benchmarks/PERF_AND_TELEMETRY.md`](docs/benchmarks/PERF_AND_TELEMETRY.md) for benchmark methodology and baseline numbers.

---

## Project Structure

```text
files-rs/
├── .github/workflows/      # Cross-platform CI (`ci.yml`) and multi-OS Release (`release.yml`)
├── assets/                 # App icons, Fluent PNGs, and bundled WSL distro icons
├── crates/
│   └── files-core/         # Shared headless core crate (bulk_ops, git_service, tag_service, thumbnail_cache, etc.)
├── docs/
│   ├── specs/              # Architecture audit, core engine, GPUI plan, cross-platform & Semantic/X-Ray specs
│   ├── tasks/              # Active engineering execution plan
│   └── benchmarks/         # FPS & memory telemetry harness docs
├── locales/                # Fluent (`ftl`) localization resources
├── packaging/              # Windows ZIP, macOS DMG, Linux DEB & AppImage packaging scripts
├── src/
│   ├── main.rs             # Binary entry point (`files-gpui`, supports `--picker`)
│   ├── lib.rs              # Library root
│   ├── app/                # Decomposed AppWindow modules (keyboard, omnibar, selection, tabs, watchers, icons/thumbnails)
│   ├── app_actions/        # Decomposed action handlers (archives, context menu, file ops, preview, settings, tools)
│   ├── app_navigation.rs   # Progressive cancellable directory navigation
│   ├── app_render.rs       # Frame loop, VSync physics tick & shell composition
│   ├── app_state.rs        # Bounded caches, disk/ext indexes, pane state & session state
│   ├── wallpaper_mica.rs   # Blurred wallpaper Mica/Acrylic compositing
│   ├── config/             # AppConfig, SettingsModel, per-folder preferences
│   ├── core/               # Action registry, navigation, transfer, undo/redo, file_tools, semantic_db, xray_*
│   ├── domain/             # FileItem metadata, natural sort, domain types
│   ├── localization/       # Fluent localization loader
│   ├── platform/           # OS integrations (`windows/` Win32/COM/Shell/WSL/WIC/MF/OCR)
│   ├── storage/            # Folder size cache, preview extractors, archive service, ADS
│   └── ui/                 # Views (Details, List, Grid, Cards, Columns, Home, Settings, Preview/Peek) & components
└── Cargo.toml
```

---

## Documentation Index

- [`AGENTS.md`](AGENTS.md) — Agent guide, verification commands, and specification index
- [`docs/specs/01_ARCHITECTURE_AUDIT.md`](docs/specs/01_ARCHITECTURE_AUDIT.md) — Architectural audit & Fluent Design tokens
- [`docs/specs/02_CORE_ENGINE_SPEC.md`](docs/specs/02_CORE_ENGINE_SPEC.md) — Core engine, `CancelGuard`, caches, and thumbnail pool
- [`docs/specs/03_GPUI_IMPLEMENTATION_PLAN.md`](docs/specs/03_GPUI_IMPLEMENTATION_PLAN.md) — GPUI frontend & virtualization architecture
- [`docs/specs/04_TESTING_AND_CROSS_PLATFORM_SPEC.md`](docs/specs/04_TESTING_AND_CROSS_PLATFORM_SPEC.md) — Cross-platform `#[cfg(windows)]` rules & test plan
- [`docs/specs/05_SEMANTIC_SEARCH_AND_XRAY_SPEC.md`](docs/specs/05_SEMANTIC_SEARCH_AND_XRAY_SPEC.md) — Opt-in multimodal semantic search & IMDb X-Ray spec
- [`docs/specs/06_COMPETITIVE_ANALYSIS_AND_ROADMAP.md`](docs/specs/06_COMPETITIVE_ANALYSIS_AND_ROADMAP.md) — Competitive analysis & micro-feature parity roadmap
- [`docs/benchmarks/PERF_AND_TELEMETRY.md`](docs/benchmarks/PERF_AND_TELEMETRY.md) — Performance benchmark & telemetry guide
