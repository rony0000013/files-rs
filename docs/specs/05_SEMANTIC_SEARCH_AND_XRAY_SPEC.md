# Specification 05 — Pluggable Multimodal Semantic Search (DigUp) & IMDb X-Ray Character Identification

> **Status:** Design Specification (Late-2026 Edition — Opt-In, Zero-Lock-In Dual Runtime)
> **Scope:** Cross-platform (`Windows`, `macOS`, `Linux`), scales to **4–5 TB movie libraries**, preserves **`< 80 MB` idle RAM** when disabled or idle.

---

## 1. Core Architectural Principles

1. **100% Opt-In & Zero Bloat:** No ML weights or inference runtimes ship in the base binary. Users explicitly opt in per folder via `Settings → Search & Indexing`, and models download on demand through `src/core/optional_components.rs` with SHA-256 verification via `src/core/hash_checker.rs`.
2. **One Unified Space First (`EmbeddingGemma 2`):** Instead of stitching together separate incompatible text, image, and audio models, the recommended default uses **`google/embeddinggemma-2`** (Apache 2.0, **740M total** = modular **270M text + 170M vision + 300M audio**) mapping **text, code, images, video, and audio** into a single unified **`768-d`** space with **selective modality encoder loading** and **Matryoshka (MRL)** dimension truncation (`768 → 512 → 256 → 128`).
3. **Dual-Runtime Pluggable Manifest (Future-Proof):** All models are declared in a versioned `models.json` manifest behind stable Rust traits (`MultimodalEmbedder`, `FaceDetector`, `FaceEmbedder`, `AsrDiarizer`, `Reranker`), supporting two runtimes with zero code changes when better models arrive:
   - **`GGUF` (`llama.cpp` sidecar / crate):** Best for decoder-based unified multimodal & LLM embedders (`EmbeddingGemma 2`, `Qwen3-VL-Embedding`, `Harrier-OSS-V1`) with `Q4_K_M` / `Q5_K_M` / `FP16` quantization across Vulkan, CUDA, Metal, and CPU.
   - **`ONNX Runtime` (`ort` / `sherpa-onnx`):** Best for fixed-shape encoders (`SCRFD`, `EdgeFace`, `AuraFace`, `AdaFace`, `SigLIP 2`, `Parakeet`, `Moonshine`, `WeSpeaker`) with DirectML, CUDA, CoreML, and CPU execution providers.
4. **Resumable, Zero-Rework Indexing:** Every indexed file is keyed by `(file_size, mtime_ns, fast_xxhash_64)`. App restarts, binary updates, and file moves never trigger redundant re-embedding.

---

## 2. Verified Late-2026 Model Matrix

### A. Unified Multimodal & Text Embedding Models

| Model | Modalities | Size | License | Runtime | MRL | Context | Role |
|---|---|---|---|---|---|---|---|
| **`EmbeddingGemma 2`** (`google/embeddinggemma-2`) | **Text + Code + Image + Video + Audio** | **740M** (270M text + 170M vision + 300M audio) | **Apache 2.0** | GGUF / ONNX | **Yes** (`768/512/256/128`) | **8K** | **Primary default across PCs** — selective encoder loading saves RAM |
| **`Qwen3-VL-Embedding`** (`2B` / `8B`) | Text + Image + Video + Charts/PDFs | 2B – 8B | **Apache 2.0** | GGUF | Yes | **32K** | **Tier C power user** — SOTA visual docs, OCR, & complex scene RAG |
| **`SigLIP 2`** (`ViT-B` / `So400M` NaFlex) | Text + Image/Keyframe | 86M – 400M | **Apache 2.0** | ONNX | Fixed | Short | High-throughput pure visual-frame specialist |
| **`Jina CLIP v2`** | Text + Image (89 languages) | ~865M | Apache 2.0 / Comm. | ONNX | Yes | Short | Multilingual cross-modal search |
| **`Harrier-OSS-V1`** (`0.6B` / `27B`) | Pure Text / Code | 0.6B – 27B | **MIT** | GGUF | — | Long | Top MTEB v2 multilingual text specialist (`0.6B` fits any laptop) |
| **`Qwen3-Reranker-4B`** *(optional)* | Text Reranking | 4B | **Apache 2.0** | GGUF | — | Long | Stage-2 reranker over top-50 candidates |

### B. ASR & Speaker Diarization (For Videos Without Subtitles + Voice Grounding)

| Stage | Model | Runtime | Why Chosen |
|---|---|---|---|
| **Ultra-Light CPU ASR** | **Moonshine** | `sherpa-onnx` (`INT8`) | Tiny edge footprint, real-time on low-power CPUs |
| **Fast English/EU ASR** | **NVIDIA Parakeet TDT** | `sherpa-onnx` (`INT8` ONNX) | No 30-second Whisper padding overhead; blazing throughput |
| **Multilingual GPU ASR** | **`faster-whisper` `large-v3-turbo`** | CTranslate2 / `whisper.cpp` | Strongest accented speech & noise robustness |
| **CPU Speaker Diarization** | **`sherpa-onnx` (WeSpeaker / CAM++)** | ONNX | Zero-PyTorch offline "who spoke when?" |
| **GPU Speaker Diarization** | **`pyannote` Pipeline 3.1+** | PyTorch / ONNX | Lowest Diarization Error Rate (DER) on overlapping movie dialogue |

### C. IMDb X-Ray Face Detection & Character Identification

| Stage | Model | Params / Dims | License | Best For |
|---|---|---|---|---|
| **Face Detector + 5 Landmarks** | **SCRFD** (`500MF` / `2.5GF` / `10GF`) | Tiny → Medium | MIT / InsightFace | Fast bounding boxes + eye/nose/mouth alignment (supersedes RetinaFace/MTCNN) |
| **Ultra-Fast CPU Re-ID** | **`EdgeFace-Base`** | **< 2M params**, ~99.7% LFW | Research / Open | Tier A/B laptops & mobile CPUs |
| **Commercially Permissive Default** | **`AuraFace-v1`** (`fal/AuraFace-v1`) | ResNet100, `512-d`, ~99.65% LFW | **Apache 2.0** | Drop-in ArcFace replacement with clean license |
| **Blurry / Dark Cinema Frames** | **`AdaFace`** | IR-50/100, `512-d` | Research | Quality-adaptive margin excels on occluded/low-light side profiles |
| **Semantic Character + Outfit Reasoning** | **`Qwen3-VL-2B/8B`** *(optional)* | 2B – 8B | **Apache 2.0** | Queries like *"who handed the folder in the red jacket?"* |

---

## 3. Hardware-Tier Auto-Configuration Matrix

On first opt-in, `files-rs` probes CPU SIMD (`AVX2`/`NEON`), system RAM, and GPU (`DirectML`, `CUDA`, `Metal`, `Vulkan`) and recommends a tier (user can always override):

| PC Tier | Runtime & Precision | Multimodal Embedder | ASR + Diarization | X-Ray Face Stack | MRL / Vector Size |
|---|---|---|---|---|---|
| **Tier A — Low-End CPU** (8 GB RAM, no GPU) | GGUF `Q4_K_M` + ONNX `INT8` | **EmbeddingGemma 2** (text+vision only; audio unloaded) | **Moonshine** + `sherpa-onnx` | Disabled (or **SCRFD-500MF + EdgeFace-Base**) | `256-d` `int8` (**256 B/vec**) |
| **Tier B — Mid-Range** (16 GB RAM, iGPU / DirectML / Metal) | GGUF `Q5_K_M` + ONNX `FP16`/`INT8` | **EmbeddingGemma 2** (all 3 encoders loaded on demand) | **Parakeet TDT** + `sherpa-onnx` WeSpeaker | **SCRFD-2.5GF + AuraFace-v1** | `512-d` `f16` (**1 KB/vec**) |
| **Tier C — High-End GPU** (8+ GB VRAM, CUDA/Vulkan) | GGUF `FP16` / CUDA + ONNX `FP16` | **EmbeddingGemma 2** or **Qwen3-VL-Embedding-2B/8B** | **`faster-whisper large-v3-turbo`** + `pyannote 3.1` | **SCRFD-10GF + AuraFace-v1 / AdaFace** | `768-d` `f16` (**1.5 KB/vec**) |

---

## 4. Scaling to **4–5 TB of Movies** (~2,000–2,500 Titles)

Never embed raw video bytes. Index progressively in **4 independent, resumable tiers** inside a single `semantic.db` (SQLite + FTS5) plus **lazy `memmap2` quantized vector shards**:

1. **Tier 1 — Metadata + Subtitles FTS5 (Default, Zero ML):**
   - Parsed title/year/codec/folder + sidecar `.srt`/`.vtt`/`.ass` + embedded subtitle streams via `ffmpeg`.
   - **Disk:** ~60–150 MB · **Scan:** ~5–15 min · **Query:** `< 15 ms`.
2. **Tier 2 — Unified Text + Dialogue Embeddings (`EmbeddingGemma 2`, MRL `256-d` `int8`):**
   - Chunked subtitles/plot/notes (~200 chunks/movie ≈ 500k chunks total).
   - **Disk:** `500,000 × 256 B` ≈ **128 MB** · **Hybrid BM25 + Cosine (RRF):** `< 20 ms`.
3. **Tier 3 — Scene Keyframe + Audio Segment Embeddings (Per-Folder Opt-In):**
   - FFmpeg scene-change keyframes (`select='gt(scene,0.35)'`, ~120 frames/movie ≈ 300k keyframes) into the **exact same `EmbeddingGemma 2` unified space**!
   - **Disk:** `300,000 × 256 B (MRL int8)` ≈ **77 MB** (or `~307 MB` at `512-d f16`).
   - **Pause-aware:** automatically yields on battery or heavy foreground CPU/GPU load.
4. **Tier 4 — Missing-Subtitle ASR (`Moonshine` / `Parakeet` / `faster-whisper`):**
   - Triggered **only** for videos with zero embedded or sidecar subtitles.

**Idle RAM Guarantee:** Startup opens only the SQLite header (`< 2 MB`). Vector shards are `mmap`'d lazily when the user types `~` in the Omnibar and released after idle timeout.

---

## 5. IMDb X-Ray Character + Voice Grounding Pipeline

Reuses the exact same FFmpeg scene keyframes from Tier 3 — **zero redundant video decode**:

1. **Stage A — Cast Roster (Zero-ML, Instant):**
   - Parse `(title, year)` from filename/folder → match against optional cached local cast DB or user-enabled TMDB lookup (`movie_id → [(actor_name, character_name, headshot_path)]`).
2. **Stage B — Face Detection, Alignment & Clustering (Local ONNX):**
   - **SCRFD** → 5-point affine warp (`112×112`) → **`EdgeFace-Base`** (CPU) or **`AuraFace-v1` / `AdaFace`** (`512-d`).
   - Cluster recurring faces across keyframes (`cosine >= 0.55` / HDBSCAN) into merged timestamp spans (`[04:12–04:48, 12:05–13:10, ...]`).
3. **Stage C — Voice Diarization Cross-Check (Optional):**
   - Align `sherpa-onnx` WeSpeaker / `pyannote` speaker segments with visible faces speaking on screen to resolve off-screen dialogue and side-profile shots.
4. **Stage D — Auto-Naming & X-Ray Timeline Search:**
   - **Auto mode:** Embed cast headshots and match cluster centroids (`confidence >= 0.50`) → `"Character Name (Actor Name)"`.
   - **Offline-only mode:** User names each top face cluster once; propagates across all scenes and sequels.
   - Stored in `xray_appearances(file_id, character, actor, start_ms, end_ms, source, confidence)`. Searching `~bridge fight character:"Indiana Jones"` jumps directly to the exact movie and timestamp in the FFmpeg Peek player.

---

## 6. Pluggable Implementation Phases

1. **Phase A:** `semantic_db.rs` (SQLite FTS5 + resumable `(size, mtime_ns, xxhash64)` Tier 1 metadata/subtitle indexer + `Settings → Search & Indexing` allowlist & pre-scan size/ETA estimator).
2. **Phase B:** `model_registry.rs` (`models.json` manifest + hardware-tier auto-selector + `optional_components.rs` downloaders verified by `src/core/hash_checker.rs`).
3. **Phase C:** Dual runtime adapters behind Cargo features (`semantic-gguf` for `EmbeddingGemma 2` / `Qwen3-VL-Embedding` / `Harrier-OSS-V1`, `semantic-onnx` for `SCRFD` / `EdgeFace` / `AuraFace` / `AdaFace` / `Parakeet` / `Moonshine` / `WeSpeaker`).
4. **Phase D:** `xray_indexer.rs` + clickable character/scene timeline pills inside the borderless FFmpeg Peek player.
