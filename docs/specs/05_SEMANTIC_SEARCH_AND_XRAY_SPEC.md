# Specification 05 — Pluggable Multimodal Semantic Search (DigUp) & IMDb X-Ray Character Identification

> **Status:** Design Specification (Opt-In, Future-Proof Model Registry)
> **Scope:** Cross-platform (`Windows`, `macOS`, `Linux`), scales to **4–5 TB movie libraries**, preserves **`< 80 MB` idle RAM** when disabled or idle.

---

## 1. Core Architectural Principles

1. **100% Opt-In & Zero Bloat:** No ML weights or runtimes ship inside the base binary. Users explicitly opt in per folder via `Settings → Search & Indexing` and download models on demand through `src/core/optional_components.rs`.
2. **Swappable Model Manifest (Zero Code Changes for Future Models):** Every encoder is declared in a versioned JSON manifest (`models.json`) and loaded behind stable Rust traits:
   - `TextEmbedder` — maps text chunks / queries → L2-normalized `Vec<f32>` (truncated via Matryoshka MRL when supported).
   - `VisionEmbedder` — maps RGB image / video keyframes → shared multimodal embedding space.
   - `FaceDetector` — detects bounding boxes + 5-point landmarks (`eyes`, `nose`, `mouth`).
   - `FaceEmbedder` — maps aligned `112×112` face crop → 512-d identity vector.
   - `Transcriber` — optional audio-to-timestamped-text engine (e.g. `whisper.cpp`) for videos lacking subtitles.
3. **Resumable, Zero-Rework Indexing:** Every indexed file is keyed by `(file_size, mtime_ns, fast_xxhash_64)`. App restarts, binary upgrades, and file moves never trigger redundant re-embedding.
4. **Hardware-Adaptive Execution:** Runtime auto-detects CPU SIMD (`AVX2`/`NEON`), system RAM, and GPU (`DirectML` on Windows AMD/Intel/NVIDIA, `CUDA`, `Metal` on macOS, `CoreML`, or CPU fallback) and recommends the right model tier automatically.

---

## 2. Recommended Latest Multimodal & Face Models (2025/2026)

All recommended defaults prefer **permissive commercial-friendly licenses (`Apache 2.0` / `MIT`)**, **ONNX Runtime** portability, and **Matryoshka Representation Learning (MRL)** for compact storage.

### A. Multimodal & Text Embedding Models

| Model Family | Modalities | Params | License | MRL | Best Tier / Role |
|---|---|---|---|---|---|
| **SigLIP 2** (`ViT-B` / `So400M` NaFlex) | Text + Image/Keyframe | 86M – 400M | Apache 2.0 | Fixed | **Best default visual/scene encoder** (minimal modality gap, native aspect ratio) |
| **EmbeddingGemma** | Text + Image (+ Audio variants) | ~300M – 740M | Gemma Terms | **Yes** | **Best low-end / on-device laptop model** (tiny RAM, aggressive MRL truncation) |
| **Jina CLIP v2** | Text + Image (89 languages) | ~865M | Apache 2.0 / Commercial | **Yes** | **Best multilingual cross-modal search** (query movies in Hindi/English/Japanese/etc.) |
| **Qwen3-VL Embedding** (`2B` / `8B`) | Text + Image + Charts/Docs | 2B – 8B | Apache 2.0 | **Yes** | **Best high-end GPU model** (SOTA document, OCR, subtitle, and complex scene RAG) |

### B. Face Detection & Recognition Models (IMDb X-Ray Pipeline)

| Stage | Model | Notes | License |
|---|---|---|---|
| **Detection + 5-Point Landmarks** | **SCRFD** (`500MF` / `2.5GF` / `10GF`) | Fast anchor-based detector; supersedes RetinaFace/MTCNN on CPU and GPU | MIT / InsightFace |
| **Identity Embedding (Recommended)** | **AuraFace** (ResNet100, 512-d) | Permissive drop-in replacement for ArcFace weights without dataset license restrictions | **Apache 2.0** |
| **Low-Res / Motion-Blur Frames** | **AdaFace** (512-d) | Quality-adaptive margin excels on dark/blurry cinema frames and side profiles | MIT |

---

## 3. Hardware-Tier Capability Matrix

| PC Profile | Recommended Execution Provider | Semantic / Scene Model | Face X-Ray Model | Quantization |
|---|---|---|---|---|
| **Tier A — Low-End CPU** (8 GB RAM, no GPU) | ONNX CPU (`AVX2` / `NEON`) | Metadata + Subtitles FTS5 only, or **EmbeddingGemma** (MRL `256-d`) | Disabled by default (or **SCRFD-500MF** on demand) | `INT8` |
| **Tier B — Mid-Range** (16 GB RAM, iGPU / older GPU) | DirectML / Metal / CoreML | **SigLIP 2 ViT-B** (`768-d` → `f16`) | **SCRFD-2.5GF + AuraFace** | `FP16` / `INT8` |
| **Tier C — High-End GPU** (8+ GB VRAM) | CUDA / TensorRT / DirectML | **SigLIP 2 So400M** or **Qwen3-VL-2B** | **SCRFD-10GF + AuraFace / AdaFace** | `FP16` |

---

## 4. Scaling to **4–5 TB of Movies** (~2,000–2,500 Titles)

Never embed raw video bytes. Index progressively in 4 independent, resumable tiers stored in a single `semantic.db` (SQLite + FTS5) plus **memory-mapped (`memmap2`) quantized vector shards**:

1. **Tier 1 — Metadata + Subtitles FTS5 (Default, Zero ML):**
   - Parsed title/year/codec/folder + sidecar `.srt`/`.vtt`/`.ass` + embedded subtitle tracks via `ffmpeg`.
   - **Size:** ~60–150 MB · **Scan:** ~5–15 min · **Query:** `< 15 ms`.
2. **Tier 2 — Text Embeddings (Opt-In):**
   - Chunked dialogue & plot synopses encoded to `f16`/`i8` vectors.
   - **Size:** ~200–400 MB · **Query:** `< 20 ms` (hybrid BM25 + cosine via Reciprocal Rank Fusion).
3. **Tier 3 — Scene Keyframe Embeddings (Per-Folder Opt-In):**
   - Extract 1 keyframe per scene change via FFmpeg (`select='gt(scene,0.35)'`, ~120 frames/movie ≈ 300k keyframes for 2,500 movies).
   - **Size:** `300,000 × 768 × 1 byte (i8)` ≈ **230 MB** (or ~460 MB at `f16`).
   - **Scan:** GPU ~30–60 min total (background resumable queue); paused automatically on battery or heavy foreground load.
4. **Tier 4 — Audio Transcript (Per-Folder Opt-In):**
   - `whisper.cpp` (tiny/base/small) **only** for videos with zero embedded/sidecar subtitles.

**Idle RAM Guarantee:** At startup, only the SQLite schema header is opened (`< 2 MB`). Vector shards are `mmap`'d lazily when the user enters a semantic query (`~` prefix in Omnibar) and unmapped after idle timeout.

---

## 5. IMDb X-Ray-Style Automatic Character & Actor Identification

Reuses the exact same FFmpeg scene keyframes from Tier 3 — **zero extra video decoding**:

1. **Stage A — Cast Roster (Zero-ML, Instant):**
   - Parse `(title, year)` from filename/folder.
   - Match against an optional cached local cast database or user-enabled TMDB lookup (`movie_id → [(actor_name, character_name, headshot_path)]`).
2. **Stage B — Face Detection, Alignment & Clustering (Local ONNX):**
   - Run **SCRFD** → 5-point affine alignment (`112×112`) → **AuraFace / AdaFace** `512-d` embedding.
   - Cluster recurring faces across keyframes using cosine similarity (`>= 0.55`) / HDBSCAN so each character becomes a cluster with merged timestamp spans (`[04:12–04:48, 12:05–13:10, ...]`).
3. **Stage C — Auto-Naming:**
   - **Automatic mode:** Embed the cast headshots from Stage A and match each cluster centroid (`confidence >= 0.50`) → auto-label `"Character Name (Actor Name)"`.
   - **Offline-only mode:** Present top recurring face thumbnails once; naming a cluster propagates across every scene and sequel in the library.
4. **Stage D — Unified Omnibar Search & Peek Jump:**
   - SQLite table `xray_appearances(file_id, character, actor, start_ms, end_ms, confidence)`.
   - Queries like `~bridge fight character:"Indiana Jones"` or `actor:"Harrison Ford"` return both the movie **and** exact clickable timestamps that open the FFmpeg Peek player straight to `start_ms`.

---

## 6. Phased Implementation Plan

1. **Phase A:** Add `semantic_db.rs` (SQLite FTS5 + `metadata/subtitle` Tier 1 indexer + `Settings → Search & Indexing` folder allowlist & pre-scan estimator).
2. **Phase B:** Add `model_registry.rs` (`models.json` manifest + hardware-tier auto-selector + `optional_components.rs` downloaders with SHA-256 verification via `src/core/hash_checker.rs`).
3. **Phase C:** Plug in `ort` (ONNX Runtime) behind a Cargo feature flag (`semantic-onnx`) implementing `TextEmbedder` & `VisionEmbedder` (SigLIP 2 / EmbeddingGemma / Jina CLIP v2 / Qwen3-VL).
4. **Phase D:** Add `xray_indexer.rs` (SCRFD + AuraFace clustering + optional cast roster matching + timeline pills in Peek video player).
