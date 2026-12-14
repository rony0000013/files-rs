# Detailed Comparison Report: `files-rs` vs `gelenmedya/rustyfiles` & Implementation Roadmap

**Date:** 2026-12-15  
**Baseline:** `files-rs` (commit `dee1886`, `gpui = "0.3.0"`) vs `gelenmedya/rustyfiles` (`v1.2.2`, 10.3k ★)

---

## 1. High-Level Stack & Architecture Comparison

| Dimension | `files-rs` | `gelenmedya/rustyfiles` (`v1.2.2`) |
| :--- | :--- | :--- |
| **Crate Architecture** | Single crate (`src/` — ~160 files; large modules like `src/app.rs` ~10k LOC & `src/app_actions.rs` ~6.9k LOC) | **16-crate Cargo workspace**: `rf-core`, `rf-win`, `rf-app`, `rf-archive`, `rf-convert`, `rf-nearby`, `rf-glass`, `rf-player`, `rustdecoder`, `rf-jxl`, `rf-dialog`, `rf-elevate`, `rf-shellguard`, `rf-launcher`, `rf-linux`, `rf-mac` (Swift UI + UniFFI) |
| **UI Framework** | Official crates.io **`gpui = "0.3.0"` + `gpui_platform = "0.3.0"`** (clean upstream) | `gpui-kit = "=0.9.0"` + forked `gpui-pre-windows` with custom hybrid CPU/GPU hot-swap renderer |
| **Async / Concurrency** | GPUI executors + 2-thread global Tokio runtime (`src/core/transfer.rs`) + Rayon + `StaThumbnailPool` | GPUI executors + `parking_lot` + `crossbeam-channel` + Rayon + dedicated background-priority Win32 worker threads |
| **Persistence / DB** | Bundled SQLite (`rusqlite`) for tags + JSON config/session + TSV folder-size cache | TOML/JSON settings + compact interned binary name index + disk thumbnail cache |
| **Platform Support** | Single cross-platform GPUI codebase (Windows primary, macOS/Linux compile cleanly) | Windows primary (GPUI) + native Swift macOS app sharing `rf-core`/`rf-archive`/`rf-nearby` via UniFFI + partial `rf-linux` |
| **Packaging / Updates** | PowerShell deploy script (`scripts/update-installed-app.ps1`) + `update_service.rs` | Velopack auto-updater, custom `rf-launcher`, MSI/Setup/Portable ZIP, VirusTotal CI, ARM64 CI |

---

## 2. Feature-by-Feature Matrix

| Feature Area | `files-rs` | `rustyfiles` |
| :--- | :--- | :--- |
| **View Modes** | Details, List, Cards, Grid, Columns, **Tree**, Grouped (virtualized), Home | Details, Grid, List (multi-column wrap), Columns, **Photos (justified masonry)**, Compact mode, Grouped, Home |
| **Tabs & Sessions** | Tabs, tear-out/docking, pin/reorder, Dual-Pane (H/V), auto-restore last session | Tabs, tear-out, pin/rename, Dual-Pane, **named saved sessions/workspaces**, **Bookmarks bar**, **Shelf** (staging tray) |
| **Sorting & Columns** | Zero-alloc `natural_cmp`, folders-first/files-first/interleaved, Git status column, custom folder prefs | Multi-column sort (`Shift+Click`), Windows shell property columns (`prop_cols`), media duration column, auto-sized columns |
| **Search & Indexing** | **Rich AQS syntax** (`kind:`, `size:`, `date:`, `tag:`, `content:`, `meta:`, `re:`, `is:`), Thompson NFA regex, `nucleo` fuzzy, content & metadata search | **Instant NTFS USN Journal + MFT global name index** (3.6M files in `0.38 s`, `0.2 s` incremental catch-up without admin), **Global Quick Search (`Alt+Space`)**, Everything integration |
| **Copy / Move / Delete** | Async streaming copy/move/delete with pause/resume/cancel, conflict dialog, undo/redo, Status Center | **Adaptive `fastcopy`** (multi-threaded on SSDs, 1-thread on HDDs, byte verify, speed cap), **`fastrecycle`** (`$Recycle.Bin` atomic move), **UAC elevation helper (`rf-elevate`)** |
| **Archives** | Browse/extract/create ZIP, 7z, TAR, GZ, BZ2, XZ, ZST, LZMA | Browse ZIP, 7z, **RAR (`rarchive`)**, TAR, **ISO/UDF (`hadris-iso`)**; **in-place editing** of ZIP/7z/TAR; parallel deflate/extract |
| **Previews & Quick Look** | In-app Preview Pane & Peek window: **WYSIWYG Office (`DOCX/XLSX/PPTX`)**, **SQLite schema**, **PE/ELF/Mach-O/WASM binary inspector**, PDF (`pdfium`/`pdf-render`), SVG, EXIF/ID3, Media Foundation video | **DirectLook** (separate process): **side-by-side 2-file diff**, syntax highlighting (`syntect`), **`.eml` email**, **font preview (`ttf-parser`)**, **OCR (`Windows.Media.Ocr`)**, custom hardware video decoder (`rustdecoder`), JPEG XL (`rf-jxl`), lyrics |
| **Power Tools** | Bulk rename, folder-size cache (HDD-aware), Git status/branch/clone, file lock check, checksums, ADS, BitLocker, WSL start/stop, Picker mode (`--picker`) | **Disk Usage Treemap + Duplicate Finder**, **Format Converter (`rf-convert`)**, **Auto-Organizer rules** (dry-run + undo), **Ferry** (encrypted QUIC LAN transfer), **Command Palette**, **In-app Speed Test**, **Snip tool** |
| **Windows Shell Integration** | Default FM registry, classic shell context menu, Win11 Mica/Mica Alt + `wallpaper_mica`, Jump List, Taskbar progress, Toast | Default FM + `Win+E` catch, **Open/Save Dialog DLL (`rf-dialog`)**, **HyperGlass** live WGC backdrop, experimental **Dock / Start / Desktop / Shell Replacement (`rf-shellguard`)**, Add-on store |
| **Localization** | 3 locales (`en`, `es`, `fr`) via Mozilla Fluent (`.ftl`) | **49 languages** + RTL text rendering (`unicode-bidi`) |

---

## 3. Deep Implementation Differences

### A. Startup Speed & Background Resident Mode
- **`rustyfiles`**: Achieves ~52 ms warm / ~180 ms cold folder open via optional resident background mode and a forked `gpui-pre-windows` hybrid CPU→GPU fast-start renderer.
- **`files-rs`**: Uses clean upstream `gpui 0.3.0`; async sidebar hydration removes synchronous `wsl.exe` / drive / Quick Access stalls on startup. Adding resident background mode + named-pipe IPC provides `< 60 ms` warm relaunches without forking GPUI.

### B. Directory Listing & File Operations
- **`rustyfiles`**: Uses `NtQueryDirectoryFile` / large-fetch Win32 enumeration, `fastcopy` (multi-threaded on SSDs, sequential on HDDs, optional verify & speed cap), `fastrecycle` (direct `$Recycle.Bin` `$I`/`$R` move), and `rf-elevate` for UAC.
- **`files-rs`**: Originally used `std::fs::read_dir` + per-entry `metadata()` and sequential `256 KiB` `tokio::fs` copy loops + per-path `trash::delete`.

### C. Search & Indexing
- **`rustyfiles`**: Memory-interned NTFS USN Change Journal global name index (`61 MB` for 4.8M entries, `< 0.4 s` search).
- **`files-rs`**: Superior AQS + Thompson NFA regex + `nucleo` fuzzy + content/metadata search engine, currently lacking a global filename index.

---

## 4. Strengths Summary

### What `rustyfiles` Does Better
1. Raw I/O performance engines (`fastcopy`, `fastrecycle`, batched Win32 listing, parallel archive extraction).
2. Global instant search via NTFS USN Journal name index + `Alt+Space` Quick Search.
3. Resident background tray mode for instant new-window launches.
4. Power-user tools: Shelf, Disk Usage Treemap, Duplicate Finder, Archive editing + RAR/ISO, Named Sessions, Multi-column sorting, Photos view, UAC elevation, 2-file Diff + OCR, Format Converter, Auto-Organizer, Command Palette, Ferry LAN transfer.
5. 49 languages + RTL support, Velopack auto-updates, in-app Speed Test.

### What `files-rs` Does Better
1. Clean upstream `gpui 0.3.0` (no GPUI fork drift).
2. Single-codebase cross-platform GPUI architecture (Windows, macOS, Linux).
3. Superior AQS query syntax + regex + content/metadata search.
4. Richer document/developer previews (WYSIWYG Office, SQLite inspector, PE/ELF/Mach-O/WASM binary inspector, Tree view).
5. Focused Windows 11 Fluent Unibody Design without OS-shell replacement scope creep.
6. Strong automated test discipline (1,217+ unit tests, zero-warning `clippy`).

---

## 5. Phased Implementation Roadmap for `files-rs`

### Phase 1 — Core Speed & I/O Engine Upgrades
1. **Fast Windows Directory Enumeration** (`FindFirstFileExW` + `FindExInfoBasic` + `FIND_FIRST_EX_LARGE_FETCH`).
2. **Adaptive Multi-Threaded Copy Engine + Optional CRC32 Verification & Speed Cap** (SSD parallel pool vs HDD sequential, `1 MiB` / `256 KiB` buffers).
3. **Fast Bulk Recycle Bin** (same-volume `$Recycle.Bin` atomic `$I`/`$R` move + batched `trash::delete_all` fallback).
4. **Optional Resident Background Mode + Named Pipe IPC** (`leave_app_running_in_background` + `< 60 ms` warm relaunch).

### Phase 2 — Instant Global Search & Power Productivity
5. **NTFS USN Journal Name Index** wired under `files-rs`'s existing AQS + `nucleo` + regex engine.
6. **Command Palette (`Ctrl+Shift+P`)** over `ActionRegistry`, navigation, and settings.
7. **File Shelf / Staging Basket** for cross-folder/cross-drive batching.
8. **Named Sessions / Workspaces** (saved tab + dual-pane sets).

### Phase 3 — Storage, Archive & Preview Power-Ups
9. **Disk Usage Treemap & 3-Stage Duplicate Finder** built on `folder_size.rs`.
10. **Archive Upgrades** (ISO/UDF + RAR browsing, in-place ZIP/7z editing).
11. **Preview & Quick Look Enhancements** (2-file Diff, Windows OCR, Font & `.eml` preview, Multi-column `Shift+Click` sort, Photos masonry view).

### Phase 4 — Architecture & Ecosystem Polish
12. **Split Monolith Files** (`app.rs`, `app_actions.rs`) & optimize dev profile.
13. **UAC Elevation Helper & Optional Right-Click Format Converter**.
