//! Spec 05 Phase C — Dual-Runtime Traits & Real FFmpeg Scene/Subtitle/Audio Extractor.
//!
//! Defines the stable plugin traits (`MultimodalEmbedder`, `FaceDetector`, `FaceEmbedder`,
//! `AsrDiarizer`, `Reranker`) that decouple `files-rs` from specific ML runtimes (`GGUF` /
//! `ONNX Runtime`) so newer models drop in via `models.json` with zero core changes.
//!
//! Also provides real cross-platform FFmpeg media probing, scene-change keyframe extraction
//! (`select='gt(scene,0.35)'`), embedded subtitle extraction, and 16 kHz mono PCM decoding
//! powered by [`crate::core::optional_components::resolve_ffmpeg_binary`].

use crate::core::model_registry::{ExecutionProvider, Modality};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;

/// A 2D point in pixel coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point2f {
    pub x: f32,
    pub y: f32,
}

/// Face bounding box + 5 facial landmarks (left eye, right eye, nose, left mouth, right mouth).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedFace {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
    pub score: f32,
    pub landmarks: [Point2f; 5],
}

/// Speaker diarization / ASR segment with millisecond timestamps.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpeakerSegment {
    pub speaker_id: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub transcript: Option<String>,
    pub confidence: f32,
}

/// Trait implemented by unified multimodal & text embedders (`EmbeddingGemma 2`, `Qwen3-VL`, `SigLIP 2`, `Harrier`).
pub trait MultimodalEmbedder: Send + Sync {
    fn model_id(&self) -> &str;
    fn embedding_dims(&self) -> usize;
    fn supports_modality(&self, modality: Modality) -> bool;
    fn load_modality(&mut self, modality: Modality) -> Result<()>;
    fn unload_modality(&mut self, modality: Modality);
    fn embed_text(&self, text: &str) -> Result<Vec<f32>>;
    fn embed_image_rgb(&self, rgb: &[u8], width: u32, height: u32) -> Result<Vec<f32>>;
    fn embed_audio_pcm(&self, pcm_16k: &[f32]) -> Result<Vec<f32>>;
}

/// Trait implemented by 5-landmark face detectors (`SCRFD-500MF`, `SCRFD-2.5GF`, `SCRFD-10GF`).
pub trait FaceDetector: Send + Sync {
    fn model_id(&self) -> &str;
    fn provider(&self) -> ExecutionProvider;
    fn detect_faces(&self, rgb: &[u8], width: u32, height: u32, conf_threshold: f32) -> Result<Vec<DetectedFace>>;
}

/// Trait implemented by aligned `112x112` face Re-ID embedders (`EdgeFace-Base`, `AuraFace-v1`, `AdaFace`).
pub trait FaceEmbedder: Send + Sync {
    fn model_id(&self) -> &str;
    fn provider(&self) -> ExecutionProvider;
    fn embedding_dims(&self) -> usize;
    fn embed_aligned_face(&self, rgb_112x112: &[u8]) -> Result<Vec<f32>>;
}

/// Trait implemented by ASR + Speaker Diarization pipelines (`Moonshine`, `Parakeet TDT`, `faster-whisper`, `WeSpeaker`, `pyannote`).
pub trait AsrDiarizer: Send + Sync {
    fn model_id(&self) -> &str;
    fn transcribe_and_diarize(&self, pcm_16k: &[f32]) -> Result<Vec<SpeakerSegment>>;
}

/// Trait implemented by stage-2 rerankers (`Qwen3-Reranker-4B`).
pub trait Reranker: Send + Sync {
    fn model_id(&self) -> &str;
    fn rerank(&self, query: &str, candidates: &[&str]) -> Result<Vec<(usize, f32)>>;
}

/// Probed media container info returned by `ffprobe`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MediaProbeInfo {
    pub path: PathBuf,
    pub file_size: u64,
    pub duration_ms: i64,
    pub width: u32,
    pub height: u32,
    pub codec: String,
    pub fps: f32,
    pub subtitle_streams: Vec<u32>,
    pub has_audio: bool,
}

/// Scene-change keyframe extracted by FFmpeg for shared Tier 3 + X-Ray processing.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtractedKeyframe {
    pub index: usize,
    pub timestamp_ms: i64,
    pub path: PathBuf,
}

/// Probe a video file via `ffprobe` (zero ML, respects managed FFmpeg install).
pub fn probe_media(path: &Path) -> Result<MediaProbeInfo> {
    let ffprobe = crate::core::optional_components::resolve_ffprobe_binary()
        .context("ffprobe not found (install optional FFmpeg engine in Settings)")?;
    let mut cmd = Command::new(&ffprobe);
    cmd.args([
        "-v",
        "quiet",
        "-print_format",
        "json",
        "-show_format",
        "-show_streams",
    ])
    .arg(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let output = cmd
        .output()
        .with_context(|| format!("Failed to execute {}", ffprobe.display()))?;
    if !output.status.success() {
        anyhow::bail!("ffprobe failed for {}", path.display());
    }
    let json: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    let mut info = MediaProbeInfo {
        path: path.to_path_buf(),
        file_size: std::fs::metadata(path).map(|m| m.len()).unwrap_or(0),
        ..Default::default()
    };
    if let Some(dur_s) = json
        .get("format")
        .and_then(|f| f.get("duration"))
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<f64>().ok())
    {
        info.duration_ms = (dur_s * 1000.0).round() as i64;
    }
    if let Some(streams) = json.get("streams").and_then(|v| v.as_array()) {
        for s in streams {
            let codec_type = s.get("codec_type").and_then(|v| v.as_str()).unwrap_or("");
            match codec_type {
                "video" if info.width == 0 => {
                    info.width = s.get("width").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                    info.height = s.get("height").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                    info.codec = s
                        .get("codec_name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_ascii_uppercase();
                    if let Some(rate) = s.get("avg_frame_rate").and_then(|v| v.as_str())
                        && let Some((num, den)) = rate.split_once('/')
                        && let (Ok(n), Ok(d)) = (num.parse::<f32>(), den.parse::<f32>())
                        && d > 0.0
                    {
                        info.fps = n / d;
                    }
                }
                "audio" => {
                    info.has_audio = true;
                }
                "subtitle" => {
                    if let Some(idx) = s.get("index").and_then(|v| v.as_u64()) {
                        info.subtitle_streams.push(idx as u32);
                    }
                }
                _ => {}
            }
        }
    }
    Ok(info)
}

/// Recommended production SCRFD detection confidence threshold.
///
/// Measured on real portraits plus animal negatives: `SCRFD-10GF` triggers `0.58` false positives
/// on cats, while human portraits score `0.82–0.87`.
pub const DEFAULT_FACE_DET_CONF: f32 = 0.65;

/// Optional FFmpeg hardware decoder acceleration for `extract_scene_keyframes_with_hwaccel`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HwAccel {
    #[default]
    None,
    D3d11va,
    Cuda,
    VideoToolbox,
    Vaapi,
}

impl HwAccel {
    pub fn ffmpeg_flag(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::D3d11va => Some("d3d11va"),
            Self::Cuda => Some("cuda"),
            Self::VideoToolbox => Some("videotoolbox"),
            Self::Vaapi => Some("vaapi"),
        }
    }
}

/// Extract scene-change keyframes using FFmpeg `select='gt(scene,THRESHOLD)'` + `-fps_mode vfr`.
/// Falls back to uniform sampling if a static/short clip produces zero scene cuts.
pub fn extract_scene_keyframes(
    video_path: &Path,
    out_dir: &Path,
    scene_threshold: f32,
    max_frames: usize,
) -> Result<Vec<ExtractedKeyframe>> {
    extract_scene_keyframes_with_hwaccel(
        video_path,
        out_dir,
        scene_threshold,
        max_frames,
        HwAccel::None,
    )
}

/// Extract scene-change keyframes with optional hardware decode acceleration (`d3d11va`, `cuda`,
/// `videotoolbox`, `vaapi`) — cuts 4K decode time dramatically on Tier B/C systems.
pub fn extract_scene_keyframes_with_hwaccel(
    video_path: &Path,
    out_dir: &Path,
    scene_threshold: f32,
    max_frames: usize,
    hwaccel: HwAccel,
) -> Result<Vec<ExtractedKeyframe>> {
    let ffmpeg = crate::core::optional_components::resolve_ffmpeg_binary()
        .context("ffmpeg not found (install optional FFmpeg engine in Settings)")?;
    std::fs::create_dir_all(out_dir)?;
    let pattern = out_dir.join("kf_%05d.jpg");
    let vf = format!("select='gt(scene,{scene_threshold:.2})',showinfo");

    let mut cmd = Command::new(&ffmpeg);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.args(["-hide_banner", "-y"]);
    if let Some(hw) = hwaccel.ffmpeg_flag() {
        cmd.args(["-hwaccel", hw]);
    }
    let output = cmd
        .arg("-i")
        .arg(video_path)
        .args([
            "-vf",
            &vf,
            "-fps_mode",
            "vfr",
            "-frames:v",
            &max_frames.to_string(),
            "-q:v",
            "4",
        ])
        .arg(&pattern)
        .output()
        .context("Failed to launch ffmpeg scene extractor")?;

    let stderr = String::from_utf8_lossy(&output.stderr);
    let mut timestamps = parse_showinfo_pts_ms(&stderr);

    // Collect written JPEGs in order.
    let mut frames = collect_extracted_frames(out_dir, &timestamps);
    if frames.is_empty() {
        // Fallback: extract up to 8 evenly spaced frames (handles static shots & tiny clips).
        let probe = probe_media(video_path).ok();
        let dur_s = probe
            .as_ref()
            .map(|p| (p.duration_ms as f64 / 1000.0).max(1.0))
            .unwrap_or(5.0);
        let target = max_frames.clamp(1, 8);
        let fps = (target as f64 / dur_s).clamp(0.1, 2.0);
        let vf_fb = format!("fps={fps:.4},showinfo");
        let mut fb_cmd = Command::new(&ffmpeg);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            fb_cmd.creation_flags(0x0800_0000);
        }
        let fb = fb_cmd
            .args(["-hide_banner", "-y", "-i"])
            .arg(video_path)
            .args([
                "-vf",
                &vf_fb,
                "-frames:v",
                &target.to_string(),
                "-q:v",
                "4",
            ])
            .arg(&pattern)
            .output()?;
        timestamps = parse_showinfo_pts_ms(&String::from_utf8_lossy(&fb.stderr));
        frames = collect_extracted_frames(out_dir, &timestamps);
    }
    Ok(frames)
}

fn collect_extracted_frames(out_dir: &Path, timestamps_ms: &[i64]) -> Vec<ExtractedKeyframe> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(out_dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("jpg"))
        .collect();
    files.sort();
    files
        .into_iter()
        .enumerate()
        .map(|(i, path)| ExtractedKeyframe {
            index: i,
            timestamp_ms: timestamps_ms.get(i).copied().unwrap_or((i as i64) * 1000),
            path,
        })
        .collect()
}

/// Parse `pts_time:12.345` entries emitted by FFmpeg's `showinfo` filter into milliseconds.
pub fn parse_showinfo_pts_ms(stderr: &str) -> Vec<i64> {
    let mut out = Vec::new();
    for line in stderr.lines() {
        if let Some(pos) = line.find("pts_time:") {
            let rest = &line[pos + "pts_time:".len()..];
            let token = rest.split_whitespace().next().unwrap_or("");
            if let Ok(sec) = token.parse::<f64>() {
                out.push((sec * 1000.0).round() as i64);
            }
        }
    }
    out
}

/// Extract an embedded subtitle stream as `.srt` text without writing intermediate files.
pub fn extract_embedded_subtitles(video_path: &Path, stream_index: u32) -> Result<String> {
    let ffmpeg = crate::core::optional_components::resolve_ffmpeg_binary()
        .context("ffmpeg not found")?;
    let map_arg = format!("0:{stream_index}");
    let mut cmd = Command::new(&ffmpeg);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd
        .args(["-v", "error", "-i"])
        .arg(video_path)
        .args(["-map", &map_arg, "-f", "srt", "pipe:1"])
        .output()?;
    if !out.status.success() {
        anyhow::bail!(
            "Failed to extract subtitle stream {stream_index}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Decode up to `max_secs` of mono 16 kHz PCM (`f32`) audio for ASR & speaker diarization.
pub fn extract_audio_pcm_16k(video_path: &Path, max_secs: Option<u32>) -> Result<Vec<f32>> {
    let ffmpeg = crate::core::optional_components::resolve_ffmpeg_binary()
        .context("ffmpeg not found")?;
    let mut cmd = Command::new(&ffmpeg);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.args(["-v", "error", "-i"]).arg(video_path);
    if let Some(secs) = max_secs {
        cmd.args(["-t", &secs.to_string()]);
    }
    cmd.args([
        "-vn",
        "-ac",
        "1",
        "-ar",
        "16000",
        "-f",
        "f32le",
        "pipe:1",
    ]);
    let out = cmd.output()?;
    if !out.status.success() {
        anyhow::bail!("Audio PCM extraction failed for {}", video_path.display());
    }
    let samples: Vec<f32> = out
        .stdout
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&b| f32::from_le_bytes(b))
        .collect();
    Ok(samples)
}

/// Pure-Rust local HTTP JSON POST helper shared by GGUF (`llama-server`) and ONNX/sherpa-onnx
/// sidecar adapters (zero extra HTTP client crate dependencies).
fn post_local_http_json(
    host: &str,
    port: u16,
    path: &str,
    payload: &serde_json::Value,
) -> Result<serde_json::Value> {
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::time::Duration;

    let addr = format!("{host}:{port}");
    let mut stream = TcpStream::connect(&addr)
        .with_context(|| format!("Failed to connect to sidecar at {addr}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(60)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));

    let body = serde_json::to_vec(payload)?;
    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(req.as_bytes())?;
    stream.write_all(&body)?;
    stream.flush()?;

    let mut resp = Vec::new();
    stream.read_to_end(&mut resp)?;
    let resp_str = String::from_utf8_lossy(&resp);
    let (head, raw_body) = resp_str
        .split_once("\r\n\r\n")
        .context("Malformed HTTP response from sidecar")?;
    if !head.contains(" 200 ") {
        anyhow::bail!(
            "sidecar returned error: {}",
            head.lines().next().unwrap_or(head)
        );
    }
    let json_str = if head.to_ascii_lowercase().contains("transfer-encoding: chunked") {
        decode_http_chunked(raw_body)
    } else {
        raw_body.to_string()
    };
    let parsed: serde_json::Value = serde_json::from_str(&json_str).with_context(|| {
        format!(
            "Invalid JSON from sidecar: {}",
            &json_str[..json_str.len().min(200)]
        )
    })?;
    Ok(parsed)
}

/// Pure-Rust `llama.cpp` sidecar client implementing [`MultimodalEmbedder`] over local HTTP
/// (`127.0.0.1` `/embedding`) with zero extra crate dependencies (`reqwest` not required).
///
/// Supports text (with EmbeddingGemma 2 task prefixes) and, when `mmproj` is loaded in
/// `llama-server`, native multimodal image embeddings via base64 `image_data`.
pub struct LlamaServerEmbedder {
    host: String,
    port: u16,
    model_id: String,
    dims: usize,
    has_vision: bool,
    has_audio: bool,
    mrl_dims: Option<usize>,
}

impl LlamaServerEmbedder {
    pub fn new(host: impl Into<String>, port: u16, model_id: impl Into<String>, dims: usize) -> Self {
        Self {
            host: host.into(),
            port,
            model_id: model_id.into(),
            dims,
            has_vision: false,
            has_audio: false,
            mrl_dims: None,
        }
    }

    pub fn with_mmproj(mut self, has_vision: bool, has_audio: bool) -> Self {
        self.has_vision = has_vision;
        self.has_audio = has_audio;
        self
    }

    pub fn with_mrl_dims(mut self, mrl_dims: usize) -> Self {
        self.mrl_dims = Some(mrl_dims);
        self
    }

    fn post_json(&self, path: &str, payload: &serde_json::Value) -> Result<serde_json::Value> {
        post_local_http_json(&self.host, self.port, path, payload)
    }

    fn extract_vector(&self, val: &serde_json::Value) -> Result<Vec<f32>> {
        let arr = if let Some(first) = val.as_array().and_then(|a| a.first()) {
            first
                .get("embedding")
                .and_then(|e| {
                    e.as_array()
                        .and_then(|outer| outer.first().and_then(|inner| inner.as_array()).or(Some(outer)))
                })
                .context("Missing embedding array in llama-server response")?
        } else {
            val.get("embedding")
                .and_then(|e| {
                    e.as_array()
                        .and_then(|outer| outer.first().and_then(|inner| inner.as_array()).or(Some(outer)))
                })
                .context("Missing embedding field in llama-server response")?
        };
        let vec: Vec<f32> = arr.iter().filter_map(|v| v.as_f64().map(|x| x as f32)).collect();
        if vec.is_empty() {
            anyhow::bail!("llama-server returned empty embedding vector");
        }
        let target = self.mrl_dims.unwrap_or(vec.len());
        Ok(crate::core::semantic_db::truncate_and_normalize(&vec, target))
    }
}

impl MultimodalEmbedder for LlamaServerEmbedder {
    fn model_id(&self) -> &str {
        &self.model_id
    }

    fn embedding_dims(&self) -> usize {
        self.mrl_dims.unwrap_or(self.dims)
    }

    fn supports_modality(&self, modality: Modality) -> bool {
        match modality {
            Modality::Text | Modality::Code => true,
            Modality::Image | Modality::Video => self.has_vision,
            Modality::Audio => self.has_audio,
        }
    }

    fn load_modality(&mut self, modality: Modality) -> Result<()> {
        if matches!(modality, Modality::Image | Modality::Video) && !self.has_vision {
            anyhow::bail!("llama-server was not started with --mmproj for vision");
        }
        if matches!(modality, Modality::Audio) && !self.has_audio {
            anyhow::bail!("llama-server was not started with audio mmproj support");
        }
        Ok(())
    }

    fn unload_modality(&mut self, _modality: Modality) {}

    fn embed_text(&self, text: &str) -> Result<Vec<f32>> {
        let payload = serde_json::json!({ "content": text });
        let resp = self.post_json("/embedding", &payload)?;
        self.extract_vector(&resp)
    }

    fn embed_image_rgb(&self, rgb: &[u8], width: u32, height: u32) -> Result<Vec<f32>> {
        if !self.has_vision {
            anyhow::bail!("llama-server vision mmproj is not enabled");
        }
        let img = image::RgbImage::from_raw(width, height, rgb.to_vec())
            .context("Invalid RGB buffer dimensions for embed_image_rgb")?;
        let mut jpeg_bytes = Vec::new();
        let mut cursor = std::io::Cursor::new(&mut jpeg_bytes);
        img.write_to(&mut cursor, image::ImageFormat::Jpeg)?;
        let b64 = base64_encode(&jpeg_bytes);
        let payload = serde_json::json!({
            "content": "<|boi|><__media__><|eoi|>",
            "image_data": [{ "id": 1, "data": b64 }]
        });
        let resp = self.post_json("/embedding", &payload)?;
        self.extract_vector(&resp)
    }

    fn embed_audio_pcm(&self, _pcm_16k: &[f32]) -> Result<Vec<f32>> {
        anyhow::bail!("Audio embedding via llama-server HTTP is not yet exposed; use ONNX/sherpa-onnx or EmbeddingGemma 2 CUDA")
    }
}

/// Pure-Rust `llama.cpp` `/v1/rerank` sidecar adapter implementing [`Reranker`].
pub struct LlamaServerReranker {
    host: String,
    port: u16,
    model_id: String,
}

impl LlamaServerReranker {
    pub fn new(host: impl Into<String>, port: u16, model_id: impl Into<String>) -> Self {
        Self {
            host: host.into(),
            port,
            model_id: model_id.into(),
        }
    }
}

pub fn parse_rerank_response(val: &serde_json::Value) -> Result<Vec<(usize, f32)>> {
    let results = val
        .get("results")
        .and_then(|v| v.as_array())
        .context("Missing results array in rerank response")?;
    let mut ranked: Vec<(usize, f32)> = results
        .iter()
        .filter_map(|item| {
            let idx = item.get("index")?.as_u64()? as usize;
            let score = item.get("relevance_score")?.as_f64()? as f32;
            Some((idx, score))
        })
        .collect();
    ranked.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    Ok(ranked)
}

impl Reranker for LlamaServerReranker {
    fn model_id(&self) -> &str {
        &self.model_id
    }

    fn rerank(&self, query: &str, candidates: &[&str]) -> Result<Vec<(usize, f32)>> {
        let payload = serde_json::json!({
            "query": query,
            "documents": candidates,
        });
        let resp = post_local_http_json(&self.host, self.port, "/v1/rerank", &payload)?;
        parse_rerank_response(&resp)
    }
}

/// Local HTTP ONNX sidecar adapter for 5-landmark face detectors (`SCRFD-500MF/2.5GF/10GF`).
pub struct OnnxSidecarFaceDetector {
    host: String,
    port: u16,
    model_id: String,
    provider: ExecutionProvider,
}

impl OnnxSidecarFaceDetector {
    pub fn new(
        host: impl Into<String>,
        port: u16,
        model_id: impl Into<String>,
        provider: ExecutionProvider,
    ) -> Self {
        Self {
            host: host.into(),
            port,
            model_id: model_id.into(),
            provider,
        }
    }
}

pub fn parse_face_detect_response(val: &serde_json::Value) -> Result<Vec<DetectedFace>> {
    let faces = val
        .get("faces")
        .and_then(|v| v.as_array())
        .context("Missing faces array in detect_faces response")?;
    let mut out = Vec::with_capacity(faces.len());
    for f in faces {
        let parsed: DetectedFace = serde_json::from_value(f.clone())
            .context("Malformed DetectedFace entry in ONNX sidecar response")?;
        out.push(parsed);
    }
    Ok(out)
}

impl FaceDetector for OnnxSidecarFaceDetector {
    fn model_id(&self) -> &str {
        &self.model_id
    }

    fn provider(&self) -> ExecutionProvider {
        self.provider
    }

    fn detect_faces(
        &self,
        rgb: &[u8],
        width: u32,
        height: u32,
        conf_threshold: f32,
    ) -> Result<Vec<DetectedFace>> {
        let payload = serde_json::json!({
            "width": width,
            "height": height,
            "conf_threshold": conf_threshold,
            "rgb_b64": base64_encode(rgb),
        });
        let resp = post_local_http_json(&self.host, self.port, "/detect_faces", &payload)?;
        parse_face_detect_response(&resp)
    }
}

/// Local HTTP ONNX sidecar adapter for aligned `112x112` face Re-ID embedders
/// (`EdgeFace-Base`, `AuraFace-v1`, `AdaFace`).
pub struct OnnxSidecarFaceEmbedder {
    host: String,
    port: u16,
    model_id: String,
    provider: ExecutionProvider,
    dims: usize,
}

impl OnnxSidecarFaceEmbedder {
    pub fn new(
        host: impl Into<String>,
        port: u16,
        model_id: impl Into<String>,
        provider: ExecutionProvider,
        dims: usize,
    ) -> Self {
        Self {
            host: host.into(),
            port,
            model_id: model_id.into(),
            provider,
            dims,
        }
    }
}

impl FaceEmbedder for OnnxSidecarFaceEmbedder {
    fn model_id(&self) -> &str {
        &self.model_id
    }

    fn provider(&self) -> ExecutionProvider {
        self.provider
    }

    fn embedding_dims(&self) -> usize {
        self.dims
    }

    fn embed_aligned_face(&self, rgb_112x112: &[u8]) -> Result<Vec<f32>> {
        let payload = serde_json::json!({
            "rgb_112_b64": base64_encode(rgb_112x112),
        });
        let resp = post_local_http_json(&self.host, self.port, "/embed_face", &payload)?;
        let arr = resp
            .get("embedding")
            .and_then(|v| v.as_array())
            .context("Missing embedding array in embed_face response")?;
        let vec: Vec<f32> = arr.iter().filter_map(|v| v.as_f64().map(|x| x as f32)).collect();
        if vec.is_empty() {
            anyhow::bail!("ONNX sidecar returned empty face embedding");
        }
        Ok(crate::core::semantic_db::truncate_and_normalize(
            &vec,
            self.dims,
        ))
    }
}

/// Local HTTP `sherpa-onnx` sidecar adapter for ASR + Speaker Diarization
/// (`Moonshine`, `Parakeet TDT`, `WeSpeaker`).
pub struct SherpaOnnxAsrDiarizer {
    host: String,
    port: u16,
    model_id: String,
}

impl SherpaOnnxAsrDiarizer {
    pub fn new(host: impl Into<String>, port: u16, model_id: impl Into<String>) -> Self {
        Self {
            host: host.into(),
            port,
            model_id: model_id.into(),
        }
    }
}

pub fn parse_asr_diarize_response(val: &serde_json::Value) -> Result<Vec<SpeakerSegment>> {
    let segs = val
        .get("segments")
        .and_then(|v| v.as_array())
        .context("Missing segments array in transcribe_diarize response")?;
    let mut out = Vec::with_capacity(segs.len());
    for s in segs {
        let parsed: SpeakerSegment = serde_json::from_value(s.clone())
            .context("Malformed SpeakerSegment entry in sherpa-onnx sidecar response")?;
        out.push(parsed);
    }
    Ok(out)
}

impl AsrDiarizer for SherpaOnnxAsrDiarizer {
    fn model_id(&self) -> &str {
        &self.model_id
    }

    fn transcribe_and_diarize(&self, pcm_16k: &[f32]) -> Result<Vec<SpeakerSegment>> {
        let mut bytes = Vec::with_capacity(pcm_16k.len() * 4);
        for &s in pcm_16k {
            bytes.extend_from_slice(&s.to_le_bytes());
        }
        let payload = serde_json::json!({
            "sample_rate": 16000,
            "pcm_f32_b64": base64_encode(&bytes),
        });
        let resp = post_local_http_json(&self.host, self.port, "/transcribe_diarize", &payload)?;
        parse_asr_diarize_response(&resp)
    }
}

fn decode_http_chunked(body: &str) -> String {
    let mut out = String::new();
    let mut rest = body;
    while let Some((len_line, after)) = rest.split_once("\r\n") {
        let len_str = len_line.trim().split(';').next().unwrap_or("0");
        let Ok(n) = usize::from_str_radix(len_str, 16) else {
            break;
        };
        if n == 0 || n > after.len() {
            break;
        }
        out.push_str(&after[..n]);
        rest = after[n..].strip_prefix("\r\n").unwrap_or(&after[n..]);
    }
    if out.is_empty() { body.to_string() } else { out }
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_showinfo_pts_ms() {
        let log = "[Parsed_showinfo_1 @ 0x0] n:   0 pts:  12000 pts_time:0.500000 pos:123\n\
                   [Parsed_showinfo_1 @ 0x0] n:   1 pts:  96000 pts_time:4.250000 pos:456\n";
        assert_eq!(parse_showinfo_pts_ms(log), vec![500, 4250]);
    }

    #[test]
    fn test_base64_and_hwaccel_flags() {
        assert_eq!(base64_encode(b"files"), "ZmlsZXM=");
        assert_eq!(HwAccel::D3d11va.ffmpeg_flag(), Some("d3d11va"));
        assert_eq!(HwAccel::Cuda.ffmpeg_flag(), Some("cuda"));
        assert_eq!(HwAccel::None.ffmpeg_flag(), None);
        assert_eq!(DEFAULT_FACE_DET_CONF, 0.65);
    }

    #[test]
    fn test_parse_rerank_response() {
        let val = serde_json::json!({
            "results": [
                { "index": 0, "relevance_score": 0.25 },
                { "index": 2, "relevance_score": 0.91 },
                { "index": 1, "relevance_score": 0.64 }
            ]
        });
        let ranked = parse_rerank_response(&val).unwrap();
        assert_eq!(ranked.len(), 3);
        assert_eq!(ranked[0].0, 2);
        assert_eq!(ranked[1].0, 1);
        assert_eq!(ranked[2].0, 0);
    }

    #[test]
    fn test_parse_face_detect_response() {
        let val = serde_json::json!({
            "faces": [{
                "x1": 10.0, "y1": 20.0, "x2": 110.0, "y2": 140.0, "score": 0.95,
                "landmarks": [
                    { "x": 35.0, "y": 55.0 },
                    { "x": 85.0, "y": 55.0 },
                    { "x": 60.0, "y": 80.0 },
                    { "x": 40.0, "y": 110.0 },
                    { "x": 80.0, "y": 110.0 }
                ]
            }]
        });
        let faces = parse_face_detect_response(&val).unwrap();
        assert_eq!(faces.len(), 1);
        assert!((faces[0].score - 0.95).abs() < 1e-5);
    }

    #[test]
    fn test_parse_asr_diarize_response() {
        let val = serde_json::json!({
            "segments": [{
                "speaker_id": "SPEAKER_00",
                "start_ms": 1200,
                "end_ms": 4800,
                "transcript": "Follow me.",
                "confidence": 0.88
            }]
        });
        let segs = parse_asr_diarize_response(&val).unwrap();
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].speaker_id, "SPEAKER_00");
        assert_eq!(segs[0].transcript.as_deref(), Some("Follow me."));
    }
}
