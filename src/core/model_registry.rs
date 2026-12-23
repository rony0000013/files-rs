//! Spec 05 Phase B — Pluggable Model Registry, `models.json` Manifest & Hardware-Tier Auto-Selector.
//!
//! Zero ML weights or runtimes ship in the base binary. Models are declared in a versioned
//! `models.json` manifest and downloaded on demand with SHA-256 verification via
//! [`crate::core::hash_checker::compute_all_hashes`].

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

/// Current version of the `models.json` manifest schema.
pub const MANIFEST_SCHEMA_VERSION: u32 = 1;

/// Inference runtime backing a model entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModelRuntime {
    /// `llama.cpp` sidecar / crate (`Q4_K_M`, `Q5_K_M`, `FP16`).
    Gguf,
    /// `ONNX Runtime` (`ort` / `sherpa-onnx`) with DirectML, CUDA, CoreML, or CPU.
    Onnx,
}

/// Functional role of a model in the Semantic Search & X-Ray pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelRole {
    MultimodalEmbedder,
    TextEmbedder,
    Reranker,
    Asr,
    Diarizer,
    FaceDetector,
    FaceEmbedder,
}

/// Modality supported by an embedding model (supports selective encoder loading).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Modality {
    Text,
    Code,
    Image,
    Video,
    Audio,
}

/// Execution provider target for inference backends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ExecutionProvider {
    Cpu,
    DirectMl { device_id: u32 },
    Cuda { device_id: u32 },
    Vulkan { device_id: u32 },
    CoreMl,
}

impl ExecutionProvider {
    pub fn label(&self) -> String {
        match self {
            Self::Cpu => "CPU".to_string(),
            Self::DirectMl { device_id } => format!("DirectML (GPU #{device_id})"),
            Self::Cuda { device_id } => format!("CUDA (GPU #{device_id})"),
            Self::Vulkan { device_id } => format!("Vulkan (GPU #{device_id})"),
            Self::CoreMl => "CoreML".to_string(),
        }
    }
}

/// Quantized storage dtype for vector shards (`memmap2`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VectorDtype {
    Int8,
    F16,
    F32,
}

impl VectorDtype {
    pub fn bytes_per_element(self) -> usize {
        match self {
            Self::Int8 => 1,
            Self::F16 => 2,
            Self::F32 => 4,
        }
    }

    pub fn bytes_per_vector(self, dims: usize) -> usize {
        match self {
            // Int8 stores a 4-byte symmetric quantization scale header per vector.
            Self::Int8 => dims + std::mem::size_of::<f32>(),
            Self::F16 => dims * 2,
            Self::F32 => dims * 4,
        }
    }

    pub fn code(self) -> u8 {
        match self {
            Self::Int8 => 1,
            Self::F16 => 2,
            Self::F32 => 3,
        }
    }

    pub fn from_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::Int8),
            2 => Some(Self::F16),
            3 => Some(Self::F32),
            _ => None,
        }
    }
}

/// A single pluggable model entry inside `models.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelSpec {
    pub id: String,
    pub display_name: String,
    pub repo_id: String,
    pub role: ModelRole,
    pub runtime: ModelRuntime,
    pub modalities: Vec<Modality>,
    pub license: String,
    pub params_label: String,
    pub approx_download_mb: u32,
    pub embedding_dims: Option<usize>,
    /// Supported Matryoshka (MRL) truncation dimensions, ordered largest-first.
    #[serde(default)]
    pub mrl_dims: Vec<usize>,
    pub context_tokens: Option<usize>,
    pub precision: String,
    /// Optional selective encoder filenames (e.g. text/vision/audio sub-encoders).
    #[serde(default)]
    pub files: Vec<ModelFileSpec>,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelFileSpec {
    pub filename: String,
    pub url: String,
    /// Expected lowercase hex SHA-256 digest (empty when user supplies local file).
    #[serde(default)]
    pub sha256: String,
    pub size_bytes: u64,
    #[serde(default)]
    pub modality: Option<Modality>,
}

/// Versioned `models.json` manifest.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelManifest {
    pub schema_version: u32,
    pub updated_at: String,
    pub models: Vec<ModelSpec>,
}

impl Default for ModelManifest {
    fn default() -> Self {
        Self::builtin_late_2026()
    }
}

impl ModelManifest {
    /// Built-in Late-2026 manifest mirroring `docs/specs/05_SEMANTIC_SEARCH_AND_XRAY_SPEC.md`.
    pub fn builtin_late_2026() -> Self {
        Self {
            schema_version: MANIFEST_SCHEMA_VERSION,
            updated_at: "2026-12".to_string(),
            models: vec![
                // A. Unified Multimodal & Text Embedding Models
                ModelSpec {
                    id: "embeddinggemma-2".into(),
                    display_name: "EmbeddingGemma 2".into(),
                    repo_id: "google/embeddinggemma-2".into(),
                    role: ModelRole::MultimodalEmbedder,
                    runtime: ModelRuntime::Gguf,
                    modalities: vec![
                        Modality::Text,
                        Modality::Code,
                        Modality::Image,
                        Modality::Video,
                        Modality::Audio,
                    ],
                    license: "Apache-2.0".into(),
                    params_label: "740M (270M text + 170M vision + 300M audio)".into(),
                    approx_download_mb: 720,
                    embedding_dims: Some(768),
                    mrl_dims: vec![768, 512, 256, 128],
                    context_tokens: Some(8192),
                    precision: "Q4_K_M / Q5_K_M / FP16".into(),
                    files: vec![],
                    notes: "Primary default: single unified 768-d space with selective modality loading.".into(),
                },
                ModelSpec {
                    id: "qwen3-vl-embedding-2b".into(),
                    display_name: "Qwen3-VL-Embedding-2B".into(),
                    repo_id: "Qwen/Qwen3-VL-Embedding-2B".into(),
                    role: ModelRole::MultimodalEmbedder,
                    runtime: ModelRuntime::Gguf,
                    modalities: vec![Modality::Text, Modality::Image, Modality::Video],
                    license: "Apache-2.0".into(),
                    params_label: "2B".into(),
                    approx_download_mb: 1650,
                    embedding_dims: Some(2048),
                    mrl_dims: vec![2048, 1024, 512, 256],
                    context_tokens: Some(32768),
                    precision: "Q5_K_M / FP16".into(),
                    files: vec![],
                    notes: "Tier C power user: visual docs, OCR, and complex scene RAG.".into(),
                },
                ModelSpec {
                    id: "qwen3-vl-embedding-8b".into(),
                    display_name: "Qwen3-VL-Embedding-8B".into(),
                    repo_id: "Qwen/Qwen3-VL-Embedding-8B".into(),
                    role: ModelRole::MultimodalEmbedder,
                    runtime: ModelRuntime::Gguf,
                    modalities: vec![Modality::Text, Modality::Image, Modality::Video],
                    license: "Apache-2.0".into(),
                    params_label: "8B".into(),
                    approx_download_mb: 5200,
                    embedding_dims: Some(4096),
                    mrl_dims: vec![4096, 2048, 1024, 512],
                    context_tokens: Some(32768),
                    precision: "Q4_K_M / FP16".into(),
                    files: vec![],
                    notes: "Tier C high-VRAM SOTA multimodal RAG embedder.".into(),
                },
                ModelSpec {
                    id: "siglip2-vit-b".into(),
                    display_name: "SigLIP 2 (ViT-B)".into(),
                    repo_id: "google/siglip2-base-patch16-naflex".into(),
                    role: ModelRole::MultimodalEmbedder,
                    runtime: ModelRuntime::Onnx,
                    modalities: vec![Modality::Text, Modality::Image, Modality::Video],
                    license: "Apache-2.0".into(),
                    params_label: "86M".into(),
                    approx_download_mb: 350,
                    embedding_dims: Some(768),
                    mrl_dims: vec![],
                    context_tokens: Some(64),
                    precision: "INT8 / FP16".into(),
                    files: vec![],
                    notes: "High-throughput pure visual-frame specialist.".into(),
                },
                ModelSpec {
                    id: "siglip2-so400m".into(),
                    display_name: "SigLIP 2 (So400M)".into(),
                    repo_id: "google/siglip2-so400m-patch16-naflex".into(),
                    role: ModelRole::MultimodalEmbedder,
                    runtime: ModelRuntime::Onnx,
                    modalities: vec![Modality::Text, Modality::Image, Modality::Video],
                    license: "Apache-2.0".into(),
                    params_label: "400M".into(),
                    approx_download_mb: 900,
                    embedding_dims: Some(1152),
                    mrl_dims: vec![],
                    context_tokens: Some(64),
                    precision: "FP16".into(),
                    files: vec![],
                    notes: "High-accuracy keyframe specialist.".into(),
                },
                ModelSpec {
                    id: "jina-clip-v2".into(),
                    display_name: "Jina CLIP v2".into(),
                    repo_id: "jinaai/jina-clip-v2".into(),
                    role: ModelRole::MultimodalEmbedder,
                    runtime: ModelRuntime::Onnx,
                    modalities: vec![Modality::Text, Modality::Image],
                    license: "Apache-2.0 / Comm.".into(),
                    params_label: "865M".into(),
                    approx_download_mb: 1700,
                    embedding_dims: Some(1024),
                    mrl_dims: vec![1024, 512, 256, 128, 64],
                    context_tokens: Some(8192),
                    precision: "FP16".into(),
                    files: vec![],
                    notes: "Multilingual (89 languages) cross-modal search.".into(),
                },
                ModelSpec {
                    id: "harrier-oss-v1-0.6b".into(),
                    display_name: "Harrier-OSS-V1 (0.6B)".into(),
                    repo_id: "microsoft/harrier-oss-v1-0.6b".into(),
                    role: ModelRole::TextEmbedder,
                    runtime: ModelRuntime::Gguf,
                    modalities: vec![Modality::Text, Modality::Code],
                    license: "MIT".into(),
                    params_label: "0.6B".into(),
                    approx_download_mb: 420,
                    embedding_dims: Some(1024),
                    mrl_dims: vec![],
                    context_tokens: Some(32768),
                    precision: "Q4_K_M / FP16".into(),
                    files: vec![],
                    notes: "Top MTEB v2 multilingual text specialist that fits any laptop.".into(),
                },
                ModelSpec {
                    id: "qwen3-reranker-4b".into(),
                    display_name: "Qwen3-Reranker-4B".into(),
                    repo_id: "Qwen/Qwen3-Reranker-4B".into(),
                    role: ModelRole::Reranker,
                    runtime: ModelRuntime::Gguf,
                    modalities: vec![Modality::Text],
                    license: "Apache-2.0".into(),
                    params_label: "4B".into(),
                    approx_download_mb: 2600,
                    embedding_dims: None,
                    mrl_dims: vec![],
                    context_tokens: Some(32768),
                    precision: "Q4_K_M / FP16".into(),
                    files: vec![],
                    notes: "Optional stage-2 reranker over top-50 candidates.".into(),
                },
                // B. ASR & Speaker Diarization
                ModelSpec {
                    id: "moonshine-int8".into(),
                    display_name: "Moonshine (INT8)".into(),
                    repo_id: "UsefulSensors/moonshine-base".into(),
                    role: ModelRole::Asr,
                    runtime: ModelRuntime::Onnx,
                    modalities: vec![Modality::Audio],
                    license: "MIT".into(),
                    params_label: "61M".into(),
                    approx_download_mb: 65,
                    embedding_dims: None,
                    mrl_dims: vec![],
                    context_tokens: None,
                    precision: "INT8".into(),
                    files: vec![],
                    notes: "Ultra-light CPU ASR via sherpa-onnx.".into(),
                },
                ModelSpec {
                    id: "parakeet-tdt-int8".into(),
                    display_name: "NVIDIA Parakeet TDT (INT8)".into(),
                    repo_id: "nvidia/parakeet-tdt-0.6b-v2".into(),
                    role: ModelRole::Asr,
                    runtime: ModelRuntime::Onnx,
                    modalities: vec![Modality::Audio],
                    license: "CC-BY-4.0".into(),
                    params_label: "0.6B".into(),
                    approx_download_mb: 620,
                    embedding_dims: None,
                    mrl_dims: vec![],
                    context_tokens: None,
                    precision: "INT8".into(),
                    files: vec![],
                    notes: "Fast English/EU ASR with zero 30s padding overhead.".into(),
                },
                ModelSpec {
                    id: "faster-whisper-large-v3-turbo".into(),
                    display_name: "faster-whisper large-v3-turbo".into(),
                    repo_id: "deepdml/faster-whisper-large-v3-turbo-ct2".into(),
                    role: ModelRole::Asr,
                    runtime: ModelRuntime::Gguf,
                    modalities: vec![Modality::Audio],
                    license: "MIT".into(),
                    params_label: "809M".into(),
                    approx_download_mb: 1620,
                    embedding_dims: None,
                    mrl_dims: vec![],
                    context_tokens: None,
                    precision: "FP16 / INT8".into(),
                    files: vec![],
                    notes: "Multilingual GPU ASR strongest on accented speech & movie noise.".into(),
                },
                ModelSpec {
                    id: "wespeaker-campplus".into(),
                    display_name: "WeSpeaker / CAM++".into(),
                    repo_id: "k2-fsa/sherpa-onnx".into(),
                    role: ModelRole::Diarizer,
                    runtime: ModelRuntime::Onnx,
                    modalities: vec![Modality::Audio],
                    license: "Apache-2.0".into(),
                    params_label: "7M".into(),
                    approx_download_mb: 28,
                    embedding_dims: Some(512),
                    mrl_dims: vec![],
                    context_tokens: None,
                    precision: "INT8 / FP32".into(),
                    files: vec![],
                    notes: "Zero-PyTorch offline speaker diarization.".into(),
                },
                ModelSpec {
                    id: "pyannote-3.1".into(),
                    display_name: "pyannote Pipeline 3.1".into(),
                    repo_id: "pyannote/speaker-diarization-3.1".into(),
                    role: ModelRole::Diarizer,
                    runtime: ModelRuntime::Onnx,
                    modalities: vec![Modality::Audio],
                    license: "MIT".into(),
                    params_label: "~35M".into(),
                    approx_download_mb: 140,
                    embedding_dims: Some(256),
                    mrl_dims: vec![],
                    context_tokens: None,
                    precision: "FP16".into(),
                    files: vec![],
                    notes: "Lowest DER on overlapping movie dialogue.".into(),
                },
                // C. IMDb X-Ray Face Detection & Re-ID
                ModelSpec {
                    id: "scrfd-500mf".into(),
                    display_name: "SCRFD-500MF".into(),
                    repo_id: "insightface/buffalo_sc".into(),
                    role: ModelRole::FaceDetector,
                    runtime: ModelRuntime::Onnx,
                    modalities: vec![Modality::Image, Modality::Video],
                    license: "MIT / InsightFace".into(),
                    params_label: "0.5 GFLOPs".into(),
                    approx_download_mb: 3,
                    embedding_dims: None,
                    mrl_dims: vec![],
                    context_tokens: None,
                    precision: "INT8 / FP32".into(),
                    files: vec![],
                    notes: "Ultra-fast 5-landmark face detector for Tier A CPUs.".into(),
                },
                ModelSpec {
                    id: "scrfd-2.5gf".into(),
                    display_name: "SCRFD-2.5GF".into(),
                    repo_id: "insightface/buffalo_s".into(),
                    role: ModelRole::FaceDetector,
                    runtime: ModelRuntime::Onnx,
                    modalities: vec![Modality::Image, Modality::Video],
                    license: "MIT / InsightFace".into(),
                    params_label: "2.5 GFLOPs".into(),
                    approx_download_mb: 4,
                    embedding_dims: None,
                    mrl_dims: vec![],
                    context_tokens: None,
                    precision: "FP16 / FP32".into(),
                    files: vec![],
                    notes: "Balanced 5-landmark face detector for Tier B laptops & iGPUs.".into(),
                },
                ModelSpec {
                    id: "scrfd-10gf".into(),
                    display_name: "SCRFD-10GF".into(),
                    repo_id: "insightface/buffalo_l".into(),
                    role: ModelRole::FaceDetector,
                    runtime: ModelRuntime::Onnx,
                    modalities: vec![Modality::Image, Modality::Video],
                    license: "MIT / InsightFace".into(),
                    params_label: "10 GFLOPs".into(),
                    approx_download_mb: 17,
                    embedding_dims: None,
                    mrl_dims: vec![],
                    context_tokens: None,
                    precision: "FP16 / FP32".into(),
                    files: vec![],
                    notes: "High-recall 5-landmark face detector for Tier C GPUs & wide cinema shots.".into(),
                },
                ModelSpec {
                    id: "edgeface-base".into(),
                    display_name: "EdgeFace-Base".into(),
                    repo_id: "Idiap/EdgeFace-Base".into(),
                    role: ModelRole::FaceEmbedder,
                    runtime: ModelRuntime::Onnx,
                    modalities: vec![Modality::Image],
                    license: "Research / Open".into(),
                    params_label: "1.8M (~99.7% LFW)".into(),
                    approx_download_mb: 8,
                    embedding_dims: Some(512),
                    mrl_dims: vec![],
                    context_tokens: None,
                    precision: "INT8 / FP32".into(),
                    files: vec![],
                    notes: "Ultra-fast CPU face Re-ID.".into(),
                },
                ModelSpec {
                    id: "auraface-v1".into(),
                    display_name: "AuraFace-v1".into(),
                    repo_id: "fal/AuraFace-v1".into(),
                    role: ModelRole::FaceEmbedder,
                    runtime: ModelRuntime::Onnx,
                    modalities: vec![Modality::Image],
                    license: "Apache-2.0".into(),
                    params_label: "ResNet100 (~99.65% LFW)".into(),
                    approx_download_mb: 260,
                    embedding_dims: Some(512),
                    mrl_dims: vec![],
                    context_tokens: None,
                    precision: "FP16 / FP32".into(),
                    files: vec![],
                    notes: "Commercially permissive Apache-2.0 drop-in ArcFace replacement.".into(),
                },
                ModelSpec {
                    id: "adaface-ir100".into(),
                    display_name: "AdaFace IR-100".into(),
                    repo_id: "mk-minchul/AdaFace".into(),
                    role: ModelRole::FaceEmbedder,
                    runtime: ModelRuntime::Onnx,
                    modalities: vec![Modality::Image],
                    license: "Research".into(),
                    params_label: "IR-100".into(),
                    approx_download_mb: 260,
                    embedding_dims: Some(512),
                    mrl_dims: vec![],
                    context_tokens: None,
                    precision: "FP16 / FP32".into(),
                    files: vec![],
                    notes: "Quality-adaptive margin excels on blurry, dark, and occluded cinema frames.".into(),
                },
            ],
        }
    }

    pub fn find(&self, id: &str) -> Option<&ModelSpec> {
        self.models.iter().find(|m| m.id == id)
    }

    pub fn load_or_default(path: &Path) -> Self {
        if let Ok(raw) = std::fs::read_to_string(path)
            && let Ok(parsed) = serde_json::from_str::<Self>(&raw)
            && parsed.schema_version == MANIFEST_SCHEMA_VERSION
        {
            return parsed;
        }
        Self::builtin_late_2026()
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("Failed to create {}", parent.display()))?;
        }
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(path, json)
            .with_context(|| format!("Failed to write {}", path.display()))?;
        Ok(())
    }
}

/// Detected GPU adapter descriptor.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GpuAdapterInfo {
    pub name: String,
    pub vendor_id: u32,
    pub dedicated_vram_mb: u64,
    pub is_integrated: bool,
    pub is_software: bool,
    pub dxgi_index: u32,
}

/// System hardware probe used for automatic Tier A/B/C model selection.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HardwareProfile {
    pub cpu_logical_cores: usize,
    pub has_avx2: bool,
    pub has_avx512f: bool,
    pub has_neon: bool,
    pub total_ram_mb: u64,
    pub gpus: Vec<GpuAdapterInfo>,
}

impl HardwareProfile {
    pub fn best_dedicated_gpu(&self) -> Option<&GpuAdapterInfo> {
        self.gpus
            .iter()
            .filter(|g| !g.is_software && !g.is_integrated)
            .max_by_key(|g| g.dedicated_vram_mb)
    }

    pub fn best_integrated_gpu(&self) -> Option<&GpuAdapterInfo> {
        self.gpus
            .iter()
            .filter(|g| !g.is_software && g.is_integrated)
            .max_by_key(|g| g.dedicated_vram_mb)
    }
}

/// Hardware tier defined in Spec 05 §3.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PcTier {
    /// Low-End CPU (≤8 GB RAM, no GPU).
    TierA,
    /// Mid-Range (16 GB RAM, iGPU / DirectML / Metal).
    TierB,
    /// High-End GPU (8+ GB VRAM, CUDA / Vulkan).
    TierC,
}

impl PcTier {
    pub fn label(self) -> &'static str {
        match self {
            Self::TierA => "Tier A — Low-End CPU",
            Self::TierB => "Tier B — Mid-Range (iGPU / DirectML / Metal)",
            Self::TierC => "Tier C — High-End Dedicated GPU",
        }
    }
}

/// Complete recommended stack for a detected [`HardwareProfile`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TierRecommendation {
    pub tier: PcTier,
    pub embedder_id: String,
    pub asr_id: String,
    pub diarizer_id: String,
    pub face_detector_id: String,
    pub face_embedder_id: String,
    pub gguf_quant: String,
    pub onnx_precision: String,
    pub preferred_provider: ExecutionProvider,
    pub mrl_dims: usize,
    pub vector_dtype: VectorDtype,
    pub bytes_per_vector: usize,
}

/// Select the Spec 05 §3 hardware tier and default model stack from a [`HardwareProfile`].
pub fn recommend_tier(profile: &HardwareProfile) -> TierRecommendation {
    if let Some(dgpu) = profile.best_dedicated_gpu()
        && dgpu.dedicated_vram_mb >= 7168
    {
        let provider = if dgpu.vendor_id == 0x10DE {
            ExecutionProvider::Cuda {
                device_id: dgpu.dxgi_index,
            }
        } else {
            ExecutionProvider::Vulkan {
                device_id: dgpu.dxgi_index,
            }
        };
        // Measured: Int8 FXVS shard is 2.7x faster and 2x smaller than software F16 on CPU search.
        let dtype = VectorDtype::Int8;
        let mrl_dims = 512;
        return TierRecommendation {
            tier: PcTier::TierC,
            embedder_id: "embeddinggemma-2".into(),
            asr_id: "faster-whisper-large-v3-turbo".into(),
            diarizer_id: "pyannote-3.1".into(),
            face_detector_id: "scrfd-10gf".into(),
            face_embedder_id: "auraface-v1".into(),
            gguf_quant: "Q8_0".into(),
            onnx_precision: "FP16".into(),
            preferred_provider: provider,
            mrl_dims,
            vector_dtype: dtype,
            bytes_per_vector: dtype.bytes_per_vector(mrl_dims),
        };
    }

    if profile.total_ram_mb >= 12288
        || profile.best_integrated_gpu().is_some()
        || profile.best_dedicated_gpu().is_some()
    {
        let provider = if cfg!(target_os = "macos") {
            ExecutionProvider::CoreMl
        } else if let Some(gpu) = profile
            .best_dedicated_gpu()
            .or_else(|| profile.best_integrated_gpu())
        {
            ExecutionProvider::DirectMl {
                device_id: gpu.dxgi_index,
            }
        } else {
            ExecutionProvider::Cpu
        };
        // Measured: MRL 256-d Int8 keeps 95.8%-100% R@1 text & 93.8% R@1 image at 260 B/vec.
        let dtype = VectorDtype::Int8;
        let mrl_dims = 256;
        return TierRecommendation {
            tier: PcTier::TierB,
            embedder_id: "embeddinggemma-2".into(),
            asr_id: "parakeet-tdt-int8".into(),
            diarizer_id: "wespeaker-campplus".into(),
            face_detector_id: "scrfd-2.5gf".into(),
            face_embedder_id: "auraface-v1".into(),
            gguf_quant: "UD-Q4_K_XL".into(),
            onnx_precision: "FP16".into(),
            preferred_provider: provider,
            mrl_dims,
            vector_dtype: dtype,
            bytes_per_vector: dtype.bytes_per_vector(mrl_dims),
        };
    }

    let dtype = VectorDtype::Int8;
    let mrl_dims = 256;
    TierRecommendation {
        tier: PcTier::TierA,
        embedder_id: "embeddinggemma-2".into(),
        asr_id: "moonshine-int8".into(),
        diarizer_id: "wespeaker-campplus".into(),
        face_detector_id: "scrfd-500mf".into(),
        face_embedder_id: "edgeface-base".into(),
        gguf_quant: "Q4_K_M".into(),
        onnx_precision: "INT8".into(),
        preferred_provider: ExecutionProvider::Cpu,
        mrl_dims,
        vector_dtype: dtype,
        bytes_per_vector: dtype.bytes_per_vector(mrl_dims),
    }
}

/// Guard based on real DirectML/CUDA benchmarks: dynamic INT8 ONNX vision/audio models
/// fall back to CPU (spiking 661%-760% CPU, up to 40x slower on Moonshine) or bloat VRAM 4.9x.
/// Dynamic INT8 is only safe on CPU text encoders (where MiniLM ran 2.0x faster).
pub fn is_dynamic_int8_recommended(provider: ExecutionProvider, role: ModelRole) -> bool {
    matches!(provider, ExecutionProvider::Cpu)
        && matches!(role, ModelRole::TextEmbedder | ModelRole::Reranker)
}

/// Probe CPU SIMD features, total RAM, and GPUs (cross-platform, zero blocking subprocesses).
pub fn detect_hardware_profile() -> HardwareProfile {
    let cpu_logical_cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);

    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    let (has_avx2, has_avx512f) = (
        std::arch::is_x86_feature_detected!("avx2"),
        std::arch::is_x86_feature_detected!("avx512f"),
    );
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    let (has_avx2, has_avx512f) = (false, false);

    let has_neon = cfg!(target_arch = "aarch64");
    let total_ram_mb = detect_total_ram_mb();
    let gpus = detect_gpus();

    HardwareProfile {
        cpu_logical_cores,
        has_avx2,
        has_avx512f,
        has_neon,
        total_ram_mb,
        gpus,
    }
}

#[cfg(windows)]
fn detect_total_ram_mb() -> u64 {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut status = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
    if ok.is_ok() {
        status.ullTotalPhys / (1024 * 1024)
    } else {
        8192
    }
}

#[cfg(not(windows))]
fn detect_total_ram_mb() -> u64 {
    #[cfg(target_os = "linux")]
    if let Ok(meminfo) = std::fs::read_to_string("/proc/meminfo") {
        for line in meminfo.lines() {
            if let Some(rest) = line.strip_prefix("MemTotal:") {
                let kb: u64 = rest
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
                if kb > 0 {
                    return kb / 1024;
                }
            }
        }
    }
    8192
}

#[cfg(windows)]
fn detect_gpus() -> Vec<GpuAdapterInfo> {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE};
    let mut out = Vec::new();
    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
        return out;
    };
    let mut idx = 0u32;
    while let Ok(adapter) = unsafe { factory.EnumAdapters1(idx) } {
        if let Ok(desc) = unsafe { adapter.GetDesc1() } {
            let name_end = desc
                .Description
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(desc.Description.len());
            let name = String::from_utf16_lossy(&desc.Description[..name_end]);
            let dedicated_vram_mb = (desc.DedicatedVideoMemory as u64) / (1024 * 1024);
            let is_software = (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0;
            // Heuristic: AMD/Intel adapters with < 2 GB dedicated video memory are integrated APUs.
            let is_integrated = !is_software && dedicated_vram_mb < 2048;
            out.push(GpuAdapterInfo {
                name,
                vendor_id: desc.VendorId,
                dedicated_vram_mb,
                is_integrated,
                is_software,
                dxgi_index: idx,
            });
        }
        idx += 1;
    }
    out
}

#[cfg(not(windows))]
fn detect_gpus() -> Vec<GpuAdapterInfo> {
    Vec::new()
}

/// Directory storing user-downloaded optional ML model weights (never in the base binary).
pub fn models_dir() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("files-rs")
        .join("models")
}

/// Verify a local model weight file against an expected SHA-256 hex digest using
/// [`crate::core::hash_checker::compute_all_hashes`].
pub fn verify_model_file_sha256(path: &Path, expected_sha256: &str) -> Result<bool> {
    if expected_sha256.trim().is_empty() {
        return Ok(path.is_file());
    }
    let cancel = AtomicBool::new(false);
    let report = crate::core::hash_checker::compute_all_hashes(path, &cancel)?;
    Ok(report.sha256.eq_ignore_ascii_case(expected_sha256.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_builtin_manifest_contains_spec_models() {
        let m = ModelManifest::builtin_late_2026();
        assert_eq!(m.schema_version, MANIFEST_SCHEMA_VERSION);
        for id in [
            "embeddinggemma-2",
            "qwen3-vl-embedding-2b",
            "siglip2-vit-b",
            "harrier-oss-v1-0.6b",
            "moonshine-int8",
            "parakeet-tdt-int8",
            "faster-whisper-large-v3-turbo",
            "wespeaker-campplus",
            "scrfd-500mf",
            "scrfd-2.5gf",
            "scrfd-10gf",
            "edgeface-base",
            "auraface-v1",
            "adaface-ir100",
        ] {
            assert!(m.find(id).is_some(), "missing spec model {id}");
        }
    }

    #[test]
    fn test_tier_selection_matrix() {
        let tier_a = HardwareProfile {
            cpu_logical_cores: 4,
            has_avx2: true,
            has_avx512f: false,
            has_neon: false,
            total_ram_mb: 8192,
            gpus: vec![],
        };
        let ra = recommend_tier(&tier_a);
        assert_eq!(ra.tier, PcTier::TierA);
        assert_eq!(ra.mrl_dims, 256);
        assert_eq!(ra.vector_dtype, VectorDtype::Int8);
        assert_eq!(ra.face_detector_id, "scrfd-500mf");
        assert_eq!(ra.face_embedder_id, "edgeface-base");

        let tier_b = HardwareProfile {
            cpu_logical_cores: 16,
            has_avx2: true,
            has_avx512f: true,
            has_neon: false,
            total_ram_mb: 16384,
            gpus: vec![GpuAdapterInfo {
                name: "AMD Radeon 780M".into(),
                vendor_id: 0x1002,
                dedicated_vram_mb: 512,
                is_integrated: true,
                is_software: false,
                dxgi_index: 0,
            }],
        };
        let rb = recommend_tier(&tier_b);
        assert_eq!(rb.tier, PcTier::TierB);
        assert_eq!(rb.mrl_dims, 256);
        assert_eq!(rb.vector_dtype, VectorDtype::Int8);
        assert_eq!(rb.bytes_per_vector, 260);

        let tier_c = HardwareProfile {
            cpu_logical_cores: 16,
            has_avx2: true,
            has_avx512f: true,
            has_neon: false,
            total_ram_mb: 32768,
            gpus: vec![GpuAdapterInfo {
                name: "NVIDIA GeForce RTX 4060 Laptop GPU".into(),
                vendor_id: 0x10DE,
                dedicated_vram_mb: 8188,
                is_integrated: false,
                is_software: false,
                dxgi_index: 0,
            }],
        };
        let rc = recommend_tier(&tier_c);
        assert_eq!(rc.tier, PcTier::TierC);
        assert_eq!(rc.mrl_dims, 512);
        assert_eq!(rc.bytes_per_vector, 516);
        assert_eq!(rc.face_detector_id, "scrfd-10gf");
        assert!(matches!(rc.preferred_provider, ExecutionProvider::Cuda { .. }));
        assert!(is_dynamic_int8_recommended(ExecutionProvider::Cpu, ModelRole::TextEmbedder));
        assert!(!is_dynamic_int8_recommended(
            ExecutionProvider::Cuda { device_id: 0 },
            ModelRole::MultimodalEmbedder
        ));
    }

    #[test]
    fn test_manifest_roundtrip_and_sha256_verify() {
        let dir = tempfile::tempdir().unwrap();
        let manifest_path = dir.path().join("models.json");
        let m = ModelManifest::builtin_late_2026();
        m.save(&manifest_path).unwrap();
        let loaded = ModelManifest::load_or_default(&manifest_path);
        assert_eq!(loaded.models.len(), m.models.len());

        let weights = dir.path().join("dummy.onnx");
        std::fs::write(&weights, b"hello world").unwrap();
        assert!(verify_model_file_sha256(
            &weights,
            "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9"
        )
        .unwrap());
        assert!(!verify_model_file_sha256(&weights, "deadbeef").unwrap());
    }
}
