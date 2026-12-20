# Researched Rust Utility Candidates & Integration Roadmap

This document catalogs open-source Rust utilities, modern Windows utility replacements, and flagship reference projects evaluated for integration into `files-rs`. All designs prioritize:
- **Zero bloat & `< 80 MB` idle RAM** (heavy/optional engines are opt-in or lazy-loaded).
- **Progressive disclosure** (clean Fluent UI matching the existing aesthetic; advanced options revealed only when needed).
- **Full cross-platform compatibility** (Windows, macOS, Linux with strict `#[cfg(windows)]` hygiene).

> Note: The local Hermes Agent search passes fell back to live web search (Firecrawl MCP/CLI was not registered inside Hermes's toolset environment). All URLs below were verified against GitHub during research.

---

## 1. Flagship Reference Projects

### [Filee](https://github.com/KnifeLemon/Filee) — Local-First File Converter
- **What it does:** Offline, private file converter with a cursor-centered radial "donut" drag-and-drop menu that shows only compatible target formats, plus CLI and watch-folder automation.
- **Natural integration into `files-rs`:**
  - **Settings toggle (`Settings → General / Tools`):** Choose trigger mode between `Modifier + Radial Dial` (hold `Ctrl` on Windows/Linux, `Option` on macOS while dragging), `Context Submenu`, or `Both`.
  - **Context-aware `Tools & Convert ▸` submenu:** Dynamically shows only relevant actions for the selected file type(s) (Images, PDFs, Video/Audio, Archives).
  - **Local "Online Tools" replacement (zero cloud uploads):**
    - *Images:* Convert (PNG/JPG/WebP/BMP/ICO/AVIF), Resize (preset % or W×H), Optimize/Compress (`oxipng` / quality slider), Strip EXIF, Rotate/Flip, Crop.
    - *PDFs:* Merge (reorderable list), Split/Extract pages, Rotate, PDF ↔ Images, Compress.
    - *Video/Audio:* Convert, Trim, Extract Audio, Video → GIF (`gifski`/`ffmpeg`), Compress.
    - *Archives:* Repack / Convert format (ZIP ↔ 7Z ↔ TAR.ZST).
  - **Progressive disclosure:** One-click actions execute immediately with Status Center progress; parameterized tools open a single compact floating popover.

### [DigUp](https://github.com/ARahim3/DigUp) — On-Device Semantic & Multimodal Search
- **What it does:** Local semantic search across documents, PDFs, photos, audio, video, and code using local embeddings and SQLite vector indexing.
- **Natural integration into `files-rs`:**
  - **Omnibar Semantic Search Mode (`~` prefix or AI toggle):** Natural-language search right alongside filename, Regex, Content, and AQS filters.
  - **Granular user controls (`Settings → Search & Indexing`):**
    - Explicit **folder allowlist / denylist** (opt-in only; nothing embedded by default).
    - Per-category toggles (`Documents / PDF`, `Code`, `Images`, `Audio`, `Video`).
    - Max file size cap, disk budget limit, pause on battery / high CPU, and a **pre-scan estimator** showing projected index size and ETA before starting.
    - Automatic exclusions for cloud-only placeholders (`CloudFilterService`), hidden/system folders, and secrets (`.env`, `.key`, `.pem`, certs).
  - **3-Tier Video Strategy (e.g., `E:\Movies` with ~500 movies / ~1 TB):**
    1. **Tier 1 — Metadata + Subtitles (Default):** Filename, folder hierarchy, container tags (title/year/codec/duration), and `.srt`/`.vtt`/embedded subtitles. **~2–5 min**, **~15–40 MB** SQLite index, **< 20 ms** search.
    2. **Tier 2 — Opt-in Audio Transcription (Whisper):** Strictly per-folder opt-in (ideal for lectures/recordings without subtitles).
    3. **Tier 3 — Opt-in Keyframe/Scene Visual Embeddings (CLIP/SigLIP/EmbeddingGemma):** Sample 1 keyframe every N seconds or on scene changes via `ffmpeg` (~100–300 vectors/movie). **~150–500 MB** index for 500 movies, **~10–30s/movie on GPU** (**~1–3 min/movie on CPU**).
  - **Retrieval speed:** SIMD/f16 cosine scan over 50k chunks runs in **< 5–15 ms**; vectors are loaded on demand / mmap'd to keep idle RAM `< 80 MB`.

---

## 2. PDF & Document Tools
- **[pdfrs](https://github.com/yingkitw/pdfrs)** — Pure-Rust PDF toolkit/CLI (Markdown↔PDF, merge/split, search with per-hit bounding boxes, redaction, rasterize to PNG). *Feature:* Pure-Rust rasterizer + hit bounding boxes for thumbnails & quick-look preview without Poppler/PDFium.
- **[pdfops](https://github.com/KayZedd/pdfops)** — Single Rust binary with 31 PDF tools (CLI + MCP server + library). *Feature:* Tool suite breadth + clean JSON/command surface pattern for exposing `files-rs` actions.

---

## 3. Image, Video & Media Conversion / Optimization
- **[oxipng](https://github.com/oxipng/oxipng)** — Multithreaded lossless PNG/APNG optimizer (library + CLI). *Feature:* Embeddable `optimize` API for 1-click **"Optimize image(s)"**.
- **[gifski](https://github.com/ImageOptim/gifski)** — High-quality video-frames → GIF encoder (library + CLI). *Feature:* Library-embeddable **"Convert to GIF"** / animated thumbnail action.
- **[squish](https://github.com/MikeDre/squish)** — Local image & media compression desktop app (Rust core). *Feature:* Codec-agnostic batch compression queue with per-file progress and cancel.
- **[image-compressor](https://github.com/canja006/image-compressor)** — Target-size (KB/MB cap) compressor with SSIM/PSNR quality floor, watch folder, and headless `imgc` CLI. *Feature:* **"Compress to target size"** preset and engine/CLI/GUI separation.
- **[fmx](https://github.com/sudo-py-dev/fmx)** — `egui` converter for video/audio/images/PDF/discs with bundled FFmpeg + yt-dlp and context menu. *Feature:* Unified background conversion queue with ETA across media types.

---

## 4. Local Semantic & Metadata Search
- **[anamnesis-rust](https://github.com/Chepech/anamnesis-rust)** — Desktop semantic search (~11 MB installer): SQLite + FTS5 + `sqlite-vec` in a single file, ONNX embeddings, hybrid BM25+vector RRF, native OS watcher. *Feature:* Best architectural model for a single-file hybrid "search by meaning" index.
- **[semstore](https://github.com/rustkit-ai/semstore)** — Embeddable Rust semantic search crate bundling BGE-Small via `fastembed` + statically linked SQLite (~6 ms over 10k entries). *Feature:* Drop-in library without requiring an external daemon.
- **[fselect](https://github.com/jhspetersson/fselect)** — SQL-like file search over EXIF, image dimensions, MIME, hash, and archive internals. *Feature:* Richer Omnibar query syntax and metadata predicates.
- **[nucleo](https://github.com/helix-editor/nucleo)** *(Already integrated)* — High-speed Unicode-correct fuzzy matcher powering instant jump/Omnibar matching.

---

## 5. File Operations, Batch Rename, Archives & Duplicates
- **[czkawka](https://github.com/qarmin/czkawka)** — Duplicate, similar-image/video/music, and empty-folder finder. *Feature:* Perceptual-hash similar-image grouping + trash-based reversible bulk delete.
- **[nomino](https://github.com/yaa110/nomino)** — Regex batch renamer (Edition 2024). *Feature:* Named regex capture groups expanded across recursive trees with live preview.
- **[ouch](https://github.com/ouch-org/ouch)** — Unified archive compression/decompression helper. *Feature:* Auto format detection, `list`, and `decompress` primitives backing virtual archives & repack tools.
- **[difftastic](https://github.com/Wilfred/difftastic)** — Structural syntax-aware diff across 30+ tree-sitter languages *(active through 2026; founded 2022)*. *Feature:* Syntax-aware side-by-side diff for our 2-file diff viewer.

---

## 6. Disk Usage, Tree & Navigation
- **[yazi](https://github.com/sxyazi/yazi)** — Async-I/O terminal file manager. *Feature:* Fully async previewer adapter pipeline decoupled from UI thread.
- **[dua-cli](https://github.com/Byron/dua-cli)** — Interactive disk-usage analyzer with treemap and `.duaignore`. *Feature:* Zoomable treemap + in-place delete & ignore patterns.
- **[dust](https://github.com/bootandy/dust)** — Intuitive `du` with hierarchical size bars. *Feature:* Compact parent/child size bar breakdown.
- **[erdtree](https://github.com/solidiquis/erdtree)** — Multithreaded tree + disk-usage utility. *Feature:* `.gitignore`-aware parallel traversal & physical-vs-logical size reporting.
- **[broot](https://github.com/Canop/broot)** — Tree navigator with fuzzy filtering, git status, and side preview. *Feature:* Tight search + status + preview workflow.
- **[cosmic-files](https://github.com/pop-os/cosmic-files)** — Native Rust file manager (GPLv3 — *study patterns only, do not copy code*). *Feature:* Native Rust thumbnail/trash/file-ops reference patterns.

---

## 7. Previewers, Clipboard, Security, Sync & Launcher Utilities
- **[rust-hover-preview](https://github.com/cosmokud/rust-hover-preview)** — Win11 hover previewer with extension→engine routing and Space/middle-click pinning. *Feature:* Declarative extension→previewer routing table.
- **[clipmonger](https://github.com/martinambrus/clipmonger)** — Cross-platform clipboard history with secret privacy filters, snippets, and CLI. *Feature:* Auto-detecting secret/privacy filters for clipboard history.
- **[clipvault](https://github.com/Festo-Wampamba/clipvault)** — Local-first SQLite clipboard manager. *Feature:* Clean per-platform `ClipboardBackend` trait (Win32 / Wayland / X11).
- **[neuron-encrypt](https://github.com/theredhacker0345/neuron-encrypt)** — AES-256-GCM-SIV + Argon2id file encryption with metadata scrubbing (EXIF/GPS/XMP/ID3) and atomic `.tmp`-then-rename writes. *Feature:* **"Sanitize copy"** (metadata scrubber) + atomic safe writes.
- **[hash-checker](https://github.com/tamld/hash-checker)** — Shared Rust core behind CLI & GUI supporting 8 digests with cooperative cancel. *Feature:* Multi-digest verification integrated with `CancelGuard`.
- **[syncthing-rust](https://github.com/juice094/syncthing-rust)** — Rust Syncthing BEP protocol implementation with block-level delta P2P sync over TLS. *Feature:* Delta-transfer patterns for remote/device sync panes.
- **[kanata](https://github.com/jtroo/kanata)** — Cross-platform keyboard remapper with hot-reloadable layers. *Feature:* Declarative layered keymap ideas for advanced shortcut profiles.
- **[komorebi](https://github.com/LGUG2Z/komorebi)** — Windows tiling window manager. *Feature:* Win32 workspace/layout tiling concepts for multi-window tab management.
- **[wisp](https://github.com/SumirSeth/wisp)** — Tiny (~3 MB) Rust+Win32 dock/launcher with inline file search, previews, and Mica/acrylic. *Feature:* Fast Alt+Space quick-jump search with inline preview.

---

## 8. Recommended Phased Integration Roadmap

| Tier | Scope | Top Candidates |
|---|---|---|
| **Tier 1 (Quick Wins)** | Low risk, high daily utility, pure Rust crates | `oxipng` (Optimize PNG), Image Resize / Target-Size compress (`image-compressor` pattern), PDF Merge/Split/Rotate (`pdfrs`), `neuron-encrypt` metadata scrubbing ("Sanitize Copy"), `nomino`-style regex capture rename |
| **Tier 2 (Core Upgrades)** | Moderate UI + engine work | Filee **Modifier + Radial Dial** & `Tools & Convert ▸` submenu (with Settings trigger toggle), `czkawka` perceptual-hash similar images, `gifski` Video→GIF, `fselect` metadata query filters, `difftastic` structural diff |
| **Tier 3 (Opt-In Heavy)** | Optional / gated features preserving `< 80 MB` idle RAM | DigUp / `anamnesis-rust` / `semstore` opt-in semantic search (with folder allowlist, disk budget, pre-scan estimator, and 3-tier video strategy), optional local `ffmpeg`/`pandoc`/`libreoffice` adapters, watch-folder auto-convert rules |
