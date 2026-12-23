//! Spec 05 Phase D — IMDb X-Ray Character + Voice Grounding Indexer.
//!
//! Reuses FFmpeg scene-change keyframes extracted for Tier 3 (zero redundant video decode):
//! - Stage A: Filename `(title, year)` parse + cast roster lookup
//! - Stage B: 5-point similarity affine warp (`112x112`) + face embedding clustering
//!   (`cosine >= 0.55`) + merged timestamp spans
//! - Stage C: Optional speaker diarization cross-check (`align_speaker_segments`)
//! - Stage D: Cast headshot centroid matching (`confidence >= 0.50`) + clickable timeline pills

use crate::core::semantic_db::{
    classify_media_kind, cosine_similarity, fast_fingerprint_64, file_size_and_mtime_ns,
    format_timestamp_ms, parse_ass_subtitles, parse_media_title_year, parse_srt_or_vtt,
    chunk_subtitles, chunk_text, IndexedFileInput, SemanticDb, XrayAppearance,
};
use crate::core::xray_runtime::{
    extract_embedded_subtitles, probe_media, DetectedFace, FaceDetector, FaceEmbedder, Point2f,
    SpeakerSegment,
};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Canonical ArcFace/InsightFace `112x112` 5-landmark target template.
pub const ARCFACE_REF_5PT: [Point2f; 5] = [
    Point2f { x: 38.2946, y: 51.6963 },
    Point2f { x: 73.5318, y: 51.5014 },
    Point2f { x: 56.0252, y: 71.7366 },
    Point2f { x: 41.5493, y: 92.3655 },
    Point2f { x: 70.7299, y: 92.2041 },
];

/// Default face clustering cosine threshold from Spec 05 §5.
pub const DEFAULT_CLUSTER_COSINE: f32 = 0.55;
/// Default cast headshot auto-naming confidence threshold from Spec 05 §5.
pub const DEFAULT_CAST_MATCH_CONFIDENCE: f32 = 0.50;
/// Default maximum gap when merging consecutive appearance timestamps into one span.
pub const DEFAULT_SPAN_MERGE_GAP_MS: i64 = 12_000;

/// 2D similarity transform (`x' = a*x - b*y + tx`, `y' = b*x + a*y + ty`).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct SimilarityTransform2D {
    pub a: f32,
    pub b: f32,
    pub tx: f32,
    pub ty: f32,
}

/// Estimate the least-squares 2D similarity transform mapping `src` landmarks onto `dst`.
pub fn estimate_similarity_transform_5pt(
    src: &[Point2f; 5],
    dst: &[Point2f; 5],
) -> SimilarityTransform2D {
    let n = 5.0f32;
    let (mut sx, mut sy, mut dx, mut dy) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for i in 0..5 {
        sx += src[i].x;
        sy += src[i].y;
        dx += dst[i].x;
        dy += dst[i].y;
    }
    sx /= n;
    sy /= n;
    dx /= n;
    dy /= n;

    let (mut denom, mut num_a, mut num_b) = (0.0f32, 0.0f32, 0.0f32);
    for i in 0..5 {
        let px = src[i].x - sx;
        let py = src[i].y - sy;
        let qx = dst[i].x - dx;
        let qy = dst[i].y - dy;
        denom += px * px + py * py;
        num_a += px * qx + py * qy;
        num_b += px * qy - py * qx;
    }
    if denom < 1e-6 {
        return SimilarityTransform2D {
            a: 1.0,
            b: 0.0,
            tx: 0.0,
            ty: 0.0,
        };
    }
    let a = num_a / denom;
    let b = num_b / denom;
    SimilarityTransform2D {
        a,
        b,
        tx: dx - (a * sx - b * sy),
        ty: dy - (b * sx + a * sy),
    }
}

/// Bilinearly warp an RGB image using a 5-point landmark alignment into `112x112x3`.
pub fn warp_face_112x112(
    rgb: &[u8],
    src_w: u32,
    src_h: u32,
    landmarks: &[Point2f; 5],
) -> Vec<u8> {
    let out_size = 112usize;
    let t = estimate_similarity_transform_5pt(landmarks, &ARCFACE_REF_5PT);
    let det = t.a * t.a + t.b * t.b;
    let mut out = vec![0u8; out_size * out_size * 3];
    if det < 1e-8 || src_w == 0 || src_h == 0 {
        return out;
    }
    let inv_a = t.a / det;
    let inv_b = -t.b / det;
    let w_i = src_w as i32;
    let h_i = src_h as i32;

    for y in 0..out_size {
        let dy = y as f32 - t.ty;
        for x in 0..out_size {
            let dx = x as f32 - t.tx;
            let sx = inv_a * dx - inv_b * dy;
            let sy = inv_b * dx + inv_a * dy;
            let x0 = sx.floor() as i32;
            let y0 = sy.floor() as i32;
            if x0 < 0 || y0 < 0 || x0 + 1 >= w_i || y0 + 1 >= h_i {
                continue;
            }
            let fx = sx - x0 as f32;
            let fy = sy - y0 as f32;
            let w00 = (1.0 - fx) * (1.0 - fy);
            let w10 = fx * (1.0 - fy);
            let w01 = (1.0 - fx) * fy;
            let w11 = fx * fy;

            let i00 = ((y0 * w_i + x0) * 3) as usize;
            let i10 = ((y0 * w_i + x0 + 1) * 3) as usize;
            let i01 = (((y0 + 1) * w_i + x0) * 3) as usize;
            let i11 = (((y0 + 1) * w_i + x0 + 1) * 3) as usize;
            let dst = (y * out_size + x) * 3;
            for c in 0..3 {
                let v = rgb[i00 + c] as f32 * w00
                    + rgb[i10 + c] as f32 * w10
                    + rgb[i01 + c] as f32 * w01
                    + rgb[i11 + c] as f32 * w11;
                out[dst + c] = v.round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

/// One detected & embedded face observation in a video frame.
#[derive(Debug, Clone)]
pub struct FaceObservation {
    pub timestamp_ms: i64,
    pub face: DetectedFace,
    pub embedding: Vec<f32>,
}

/// Clustered recurring face identity with merged timestamp spans.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FaceCluster {
    pub cluster_id: i64,
    pub centroid: Vec<f32>,
    pub sample_count: usize,
    pub spans_ms: Vec<(i64, i64)>,
    pub character_name: String,
    pub actor_name: String,
    pub confidence: f32,
    pub source: String,
}

/// Merge sorted timestamp observations into contiguous `[start_ms, end_ms]` appearance spans.
pub fn merge_timestamp_spans(mut timestamps_ms: Vec<i64>, max_gap_ms: i64) -> Vec<(i64, i64)> {
    if timestamps_ms.is_empty() {
        return Vec::new();
    }
    timestamps_ms.sort_unstable();
    let mut spans = Vec::new();
    let mut cur_start = timestamps_ms[0];
    let mut cur_end = timestamps_ms[0];
    for ts in timestamps_ms.into_iter().skip(1) {
        if ts - cur_end <= max_gap_ms {
            cur_end = cur_end.max(ts);
        } else {
            spans.push((cur_start, cur_end));
            cur_start = ts;
            cur_end = ts;
        }
    }
    spans.push((cur_start, cur_end));
    spans
}

/// Cluster recurring face embeddings via greedy centroid clustering (`cosine >= threshold`).
pub fn cluster_faces(
    observations: &[FaceObservation],
    cosine_threshold: f32,
    max_gap_ms: i64,
) -> Vec<FaceCluster> {
    struct Acc {
        sum: Vec<f32>,
        centroid: Vec<f32>,
        timestamps: Vec<i64>,
        score_sum: f32,
    }
    let mut groups: Vec<Acc> = Vec::new();

    for obs in observations {
        if obs.embedding.is_empty() {
            continue;
        }
        let mut best_idx: Option<usize> = None;
        let mut best_sim = cosine_threshold;
        for (i, g) in groups.iter().enumerate() {
            let sim = cosine_similarity(&obs.embedding, &g.centroid);
            if sim >= best_sim {
                best_sim = sim;
                best_idx = Some(i);
            }
        }
        if let Some(idx) = best_idx {
            let g = &mut groups[idx];
            for (s, &v) in g.sum.iter_mut().zip(&obs.embedding) {
                *s += v;
            }
            g.timestamps.push(obs.timestamp_ms);
            g.score_sum += obs.face.score;
            let norm = g.sum.iter().map(|v| v * v).sum::<f32>().sqrt();
            if norm > 1e-12 {
                let inv = 1.0 / norm;
                for (c, &s) in g.centroid.iter_mut().zip(&g.sum) {
                    *c = s * inv;
                }
            }
        } else {
            groups.push(Acc {
                sum: obs.embedding.clone(),
                centroid: obs.embedding.clone(),
                timestamps: vec![obs.timestamp_ms],
                score_sum: obs.face.score,
            });
        }
    }

    groups
        .into_iter()
        .enumerate()
        .map(|(i, g)| {
            let count = g.timestamps.len();
            let spans_ms = merge_timestamp_spans(g.timestamps, max_gap_ms);
            FaceCluster {
                cluster_id: (i + 1) as i64,
                centroid: g.centroid,
                sample_count: count,
                spans_ms,
                character_name: format!("Person {}", i + 1),
                actor_name: "Unknown".into(),
                confidence: (g.score_sum / count.max(1) as f32).clamp(0.0, 1.0),
                source: "offline".into(),
            }
        })
        .collect()
}

/// Match cluster centroids against cast headshot embeddings (`confidence >= threshold`).
pub fn match_clusters_to_cast(
    clusters: &mut [FaceCluster],
    cast_embeddings: &[(String, String, Vec<f32>)],
    confidence_threshold: f32,
) {
    for c in clusters.iter_mut() {
        let mut best: Option<(&str, &str, f32)> = None;
        for (character, actor, emb) in cast_embeddings {
            let sim = cosine_similarity(&c.centroid, emb);
            if sim >= confidence_threshold
                && best.map(|b| sim > b.2).unwrap_or(true)
            {
                best = Some((character.as_str(), actor.as_str(), sim));
            }
        }
        if let Some((character, actor, sim)) = best {
            c.character_name = character.to_string();
            c.actor_name = actor.to_string();
            c.confidence = sim;
            c.source = "auto".into();
        }
    }
}

/// Cross-check speaker diarization segments against visible face clusters to boost confidence
/// when voice and face overlap on screen.
pub fn align_speaker_segments(clusters: &mut [FaceCluster], segments: &[SpeakerSegment]) {
    if segments.is_empty() {
        return;
    }
    for c in clusters.iter_mut() {
        let mut overlapping = 0usize;
        for &(s_ms, e_ms) in &c.spans_ms {
            if segments
                .iter()
                .any(|seg| seg.end_ms >= s_ms && seg.start_ms <= e_ms + 1000)
            {
                overlapping += 1;
            }
        }
        if overlapping > 0 {
            let boost = 0.05 * (overlapping as f32 / c.spans_ms.len().max(1) as f32);
            c.confidence = (c.confidence + boost).clamp(0.0, 1.0);
        }
    }
}

/// Compact pill displayed inside the borderless FFmpeg Peek player timeline.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct XrayTimelinePill {
    pub label: String,
    pub character: String,
    pub actor: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub confidence: f32,
}

impl XrayTimelinePill {
    pub fn from_appearance(app: &XrayAppearance) -> Self {
        let span = if app.end_ms > app.start_ms {
            format!(
                "{}–{}",
                format_timestamp_ms(app.start_ms),
                format_timestamp_ms(app.end_ms)
            )
        } else {
            format_timestamp_ms(app.start_ms)
        };
        let label = format!("{} · {} ({:.0}%)", app.character, span, app.confidence * 100.0);
        Self {
            label,
            character: app.character.clone(),
            actor: app.actor.clone(),
            start_ms: app.start_ms,
            end_ms: app.end_ms,
            confidence: app.confidence,
        }
    }
}

/// Index a single file into Tier 1 (metadata + sidecar/embedded subtitles or text chunks).
pub fn index_file_tier1(db: &mut SemanticDb, path: &Path, probe_embedded_subs: bool) -> Result<i64> {
    let (file_size, mtime_ns) = file_size_and_mtime_ns(path)?;
    let fast_hash = fast_fingerprint_64(path)?;
    let path_str = path.to_string_lossy().into_owned();
    let filename = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let media_kind = classify_media_kind(path);
    let parsed = parse_media_title_year(filename);

    let mut width = None;
    let mut height = None;
    let mut duration_ms = None;
    let mut codec = parsed.codec.clone();
    let mut chunks: Vec<(i64, i64, String)> = Vec::new();
    let mut has_subtitles = false;

    if media_kind == "video" {
        if let Ok(info) = probe_media(path) {
            width = if info.width > 0 { Some(info.width) } else { None };
            height = if info.height > 0 { Some(info.height) } else { None };
            duration_ms = if info.duration_ms > 0 {
                Some(info.duration_ms)
            } else {
                None
            };
            if !info.codec.is_empty() {
                codec = Some(info.codec);
            }
            if probe_embedded_subs && let Some(&sub_idx) = info.subtitle_streams.first()
                && let Ok(srt) = extract_embedded_subtitles(path, sub_idx)
            {
                let cues = parse_srt_or_vtt(&srt);
                if !cues.is_empty() {
                    chunks = chunk_subtitles(&cues, 450);
                    has_subtitles = true;
                }
            }
        }
        // Look for sidecar `.srt`, `.vtt`, `.ass` next to the video.
        if !has_subtitles {
            for ext in ["srt", "vtt", "ass", "ssa"] {
                let sidecar = path.with_extension(ext);
                if sidecar.is_file()
                    && let Ok(raw) = std::fs::read_to_string(&sidecar)
                {
                    let cues = if ext == "ass" || ext == "ssa" {
                        parse_ass_subtitles(&raw)
                    } else {
                        parse_srt_or_vtt(&raw)
                    };
                    if !cues.is_empty() {
                        chunks = chunk_subtitles(&cues, 450);
                        has_subtitles = true;
                        break;
                    }
                }
            }
        }
    } else if media_kind == "subtitle" {
        if let Ok(raw) = std::fs::read_to_string(path) {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let cues = if ext == "ass" || ext == "ssa" {
                parse_ass_subtitles(&raw)
            } else {
                parse_srt_or_vtt(&raw)
            };
            chunks = chunk_subtitles(&cues, 450);
            has_subtitles = !cues.is_empty();
        }
    } else if media_kind == "document"
        && let Ok(raw) = std::fs::read_to_string(path)
    {
        chunks = chunk_text(&raw, 1000, 120)
            .into_iter()
            .map(|t| (0, 0, t))
            .collect();
    }

    if chunks.is_empty() {
        chunks.push((0, 0, parsed.title.clone()));
    }

    let file_id = db.upsert_file(&IndexedFileInput {
        path: path_str.clone(),
        file_size,
        mtime_ns,
        fast_hash,
        title: parsed.title.clone(),
        year: parsed.year,
        codec,
        width,
        height,
        duration_ms,
        media_kind: media_kind.to_string(),
        has_subtitles,
        tier_mask: 1,
    })?;

    let modality = if has_subtitles { "subtitle" } else { media_kind };
    db.replace_chunks(file_id, &parsed.title, &path_str, modality, &chunks)?;
    Ok(file_id)
}

/// Run the full Stage B–D X-Ray face detection, alignment, clustering, and DB persistence
/// over pre-extracted RGB keyframes using any pluggable `FaceDetector` + `FaceEmbedder`.
#[allow(clippy::too_many_arguments)]
pub fn run_xray_on_keyframes(
    db: &mut SemanticDb,
    file_id: i64,
    keyframes: &[(i64, Vec<u8>, u32, u32)],
    detector: &dyn FaceDetector,
    embedder: &dyn FaceEmbedder,
    cast_embeddings: &[(String, String, Vec<f32>)],
    speaker_segments: &[SpeakerSegment],
    det_conf: f32,
) -> Result<Vec<FaceCluster>> {
    let mut observations = Vec::new();
    for (ts_ms, rgb, w, h) in keyframes {
        let faces = detector.detect_faces(rgb, *w, *h, det_conf)?;
        for face in faces {
            let aligned = warp_face_112x112(rgb, *w, *h, &face.landmarks);
            let emb = embedder.embed_aligned_face(&aligned)?;
            observations.push(FaceObservation {
                timestamp_ms: *ts_ms,
                face,
                embedding: emb,
            });
        }
    }

    let mut clusters = cluster_faces(&observations, DEFAULT_CLUSTER_COSINE, DEFAULT_SPAN_MERGE_GAP_MS);
    if !cast_embeddings.is_empty() {
        match_clusters_to_cast(&mut clusters, cast_embeddings, DEFAULT_CAST_MATCH_CONFIDENCE);
    }
    align_speaker_segments(&mut clusters, speaker_segments);

    let mut rows = Vec::new();
    for c in &clusters {
        for &(start_ms, end_ms) in &c.spans_ms {
            rows.push((
                c.cluster_id,
                c.character_name.clone(),
                c.actor_name.clone(),
                start_ms,
                end_ms,
                c.source.clone(),
                c.confidence,
            ));
        }
    }
    db.replace_xray_appearances(file_id, &rows)?;
    Ok(clusters)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_similarity_transform_recovers_ref_points() {
        let t = estimate_similarity_transform_5pt(&ARCFACE_REF_5PT, &ARCFACE_REF_5PT);
        assert!((t.a - 1.0).abs() < 1e-4);
        assert!(t.b.abs() < 1e-4);
        assert!(t.tx.abs() < 1e-3);
        assert!(t.ty.abs() < 1e-3);
    }

    #[test]
    fn test_warp_face_112x112_dimensions() {
        let rgb = vec![128u8; 200 * 200 * 3];
        let warped = warp_face_112x112(&rgb, 200, 200, &ARCFACE_REF_5PT);
        assert_eq!(warped.len(), 112 * 112 * 3);
        assert_eq!(warped[(56 * 112 + 56) * 3], 128);
    }

    #[test]
    fn test_cluster_merge_and_cast_match() {
        let dummy_face = DetectedFace {
            x1: 0.0,
            y1: 0.0,
            x2: 100.0,
            y2: 100.0,
            score: 0.9,
            landmarks: ARCFACE_REF_5PT,
        };
        let obs = vec![
            FaceObservation {
                timestamp_ms: 1000,
                face: dummy_face.clone(),
                embedding: vec![1.0, 0.0, 0.0],
            },
            FaceObservation {
                timestamp_ms: 5000,
                face: dummy_face.clone(),
                embedding: vec![0.99, 0.14, 0.0],
            },
            FaceObservation {
                timestamp_ms: 40_000,
                face: dummy_face.clone(),
                embedding: vec![0.98, 0.05, 0.0],
            },
            FaceObservation {
                timestamp_ms: 6000,
                face: dummy_face,
                embedding: vec![0.0, 1.0, 0.0],
            },
        ];
        let mut clusters = cluster_faces(&obs, 0.55, 12_000);
        assert_eq!(clusters.len(), 2);
        assert_eq!(clusters[0].spans_ms, vec![(1000, 5000), (40_000, 40_000)]);

        let cast = vec![(
            "Indiana Jones".to_string(),
            "Harrison Ford".to_string(),
            vec![1.0, 0.0, 0.0],
        )];
        match_clusters_to_cast(&mut clusters, &cast, 0.50);
        assert_eq!(clusters[0].character_name, "Indiana Jones");
        assert_eq!(clusters[0].source, "auto");
        assert_eq!(clusters[1].character_name, "Person 2");
    }

    #[test]
    fn test_merge_timestamp_spans_empty_and_single() {
        assert!(merge_timestamp_spans(vec![], 5000).is_empty());
        assert_eq!(merge_timestamp_spans(vec![2500], 5000), vec![(2500, 2500)]);
    }
}
