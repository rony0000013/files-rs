//! Spec 05 Phase A — `semantic.db` (SQLite + FTS5) & Lazy `memmap2` Quantized Vector Shards.
//!
//! Designed to scale to 4–5 TB movie libraries (~2,000–2,500 titles) while keeping idle RAM
//! `< 2 MB` (startup opens only the SQLite header; vector shards are `mmap`'d lazily when the
//! user types `~` in the Omnibar and released on idle timeout).

use crate::core::model_registry::VectorDtype;
use anyhow::{Context, Result};
use memmap2::Mmap;
use rayon::prelude::*;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const SHARD_MAGIC: &[u8; 4] = b"FXVS";
const SHARD_VERSION: u32 = 1;
const SHARD_HEADER_BYTES: usize = 32;
const FINGERPRINT_SAMPLE_BYTES: usize = 64 * 1024;

/// Parsed media metadata derived purely from filename/folder without disk or ML overhead.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedMediaTitle {
    pub title: String,
    pub year: Option<i32>,
    pub codec: Option<String>,
    pub resolution: Option<String>,
}

/// Subtitle cue parsed from `.srt`, `.vtt`, or `.ass` / `.ssa`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubtitleCue {
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
}

/// Indexed text/subtitle/scene chunk.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChunkRecord {
    pub id: i64,
    pub file_id: i64,
    pub chunk_index: i64,
    pub modality: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
}

/// File entry persisted in `indexed_files` keyed by `(file_size, mtime_ns, fast_hash)`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndexedFileInput {
    pub path: String,
    pub file_size: u64,
    pub mtime_ns: i64,
    pub fast_hash: u64,
    pub title: String,
    pub year: Option<i32>,
    pub codec: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration_ms: Option<i64>,
    pub media_kind: String,
    pub has_subtitles: bool,
    pub tier_mask: i64,
}

/// Single X-Ray character/actor appearance span persisted in `xray_appearances`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct XrayAppearance {
    pub id: i64,
    pub file_id: i64,
    pub path: String,
    pub cluster_id: i64,
    pub character: String,
    pub actor: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub source: String,
    pub confidence: f32,
}

/// Cast roster entry for a movie/episode (`movie_id -> [(actor, character, headshot_path)]`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CastMember {
    pub actor_name: String,
    pub character_name: String,
    pub headshot_path: Option<String>,
}

/// Parsed `~` Omnibar semantic / X-Ray query.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SemanticQuery {
    pub text: String,
    pub character: Option<String>,
    pub actor: Option<String>,
    pub media_kind: Option<String>,
}

/// Ranked search hit from FTS5, VectorShard, or Hybrid RRF fusion.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SemanticHit {
    pub file_id: i64,
    pub chunk_id: i64,
    pub path: String,
    pub title: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub snippet: String,
    pub score: f32,
    pub matched_characters: Vec<String>,
}

/// Pre-scan estimate shown in `Settings -> Search & Indexing` before enabling a folder.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanEstimate {
    pub video_count: usize,
    pub subtitle_count: usize,
    pub image_count: usize,
    pub doc_count: usize,
    pub audio_count: usize,
    pub total_bytes: u64,
    pub est_tier1_disk_bytes: u64,
    pub est_tier2_disk_bytes: u64,
    pub est_tier3_disk_bytes: u64,
    pub est_tier1_secs: f64,
}

/// Compute a fast resumable 64-bit content fingerprint by hashing first/mid/last 64 KB + size.
/// Avoids reading multi-GB video files in full while detecting in-place edits reliably.
pub fn fast_fingerprint_64(path: &Path) -> Result<u64> {
    let mut file = std::fs::File::open(path)
        .with_context(|| format!("Failed to open {} for fingerprinting", path.display()))?;
    let size = file.metadata()?.len();
    let mut hasher = blake3::Hasher::new();
    hasher.update(&size.to_le_bytes());

    let mut buf = vec![0u8; FINGERPRINT_SAMPLE_BYTES];
    let offsets: [u64; 3] = if size <= (FINGERPRINT_SAMPLE_BYTES as u64) * 3 {
        [0, size, size]
    } else {
        [
            0,
            size / 2 - (FINGERPRINT_SAMPLE_BYTES as u64) / 2,
            size - FINGERPRINT_SAMPLE_BYTES as u64,
        ]
    };

    if size <= (FINGERPRINT_SAMPLE_BYTES as u64) * 3 {
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
    } else {
        for off in offsets {
            file.seek(SeekFrom::Start(off))?;
            let n = file.read(&mut buf)?;
            hasher.update(&buf[..n]);
        }
    }

    let digest = hasher.finalize();
    let bytes: [u8; 8] = digest.as_bytes()[..8].try_into().unwrap_or([0; 8]);
    Ok(u64::from_le_bytes(bytes))
}

/// Extract `(file_size, mtime_ns)` metadata without reading file content.
pub fn file_size_and_mtime_ns(path: &Path) -> Result<(u64, i64)> {
    let md = std::fs::metadata(path)?;
    let size = md.len();
    let mtime_ns = md
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos().min(i64::MAX as u128) as i64)
        .unwrap_or(0);
    Ok((size, mtime_ns))
}

/// Parse `(title, year, codec, resolution)` from common movie/TV filenames.
pub fn parse_media_title_year(filename: &str) -> ParsedMediaTitle {
    let stem = filename
        .rsplit_once('.')
        .map(|(s, _)| s)
        .unwrap_or(filename);
    let cleaned = stem.replace(['.', '_', '(', ')', '[', ']'], " ");
    let tokens: Vec<&str> = cleaned.split_whitespace().collect();

    let mut year: Option<i32> = None;
    let mut year_idx: Option<usize> = None;
    let mut codec: Option<String> = None;
    let mut resolution: Option<String> = None;

    for (i, tok) in tokens.iter().enumerate() {
        let low = tok.to_ascii_lowercase();
        if year.is_none()
            && tok.len() == 4
            && let Ok(y) = tok.parse::<i32>()
            && (1900..=2035).contains(&y)
        {
            year = Some(y);
            year_idx = Some(i);
        }
        if resolution.is_none()
            && matches!(low.as_str(), "480p" | "720p" | "1080p" | "2160p" | "4k" | "uhd")
        {
            resolution = Some(low.to_ascii_uppercase());
            if year_idx.is_none() {
                year_idx = Some(i);
            }
        }
        if codec.is_none()
            && matches!(
                low.as_str(),
                "x264" | "h264" | "x265" | "h265" | "hevc" | "av1" | "vp9" | "xvid"
            )
        {
            codec = Some(low.to_ascii_uppercase());
        }
    }

    let end = year_idx.unwrap_or(tokens.len()).max(1).min(tokens.len());
    let title = tokens[..end].join(" ").trim().to_string();
    ParsedMediaTitle {
        title: if title.is_empty() {
            stem.to_string()
        } else {
            title
        },
        year,
        codec,
        resolution,
    }
}

/// Parse `HH:MM:SS,mmm` or `HH:MM:SS.mmm` or `H:MM:SS.cc` timestamps into milliseconds.
fn parse_timestamp_ms(raw: &str) -> Option<i64> {
    let s = raw.trim().replace(',', ".");
    let parts: Vec<&str> = s.split(':').collect();
    let (h, m, sec_part) = match parts.len() {
        3 => (parts[0], parts[1], parts[2]),
        2 => ("0", parts[0], parts[1]),
        _ => return None,
    };
    let hours: i64 = h.trim().parse().ok()?;
    let mins: i64 = m.trim().parse().ok()?;
    let (sec_str, frac_str) = sec_part.split_once('.').unwrap_or((sec_part, "0"));
    let secs: i64 = sec_str.trim().parse().ok()?;
    let frac_digits: String = frac_str.chars().take(3).collect();
    let ms: i64 = match frac_digits.len() {
        0 => 0,
        1 => frac_digits.parse::<i64>().ok()? * 100,
        2 => frac_digits.parse::<i64>().ok()? * 10,
        _ => frac_digits.parse::<i64>().ok()?,
    };
    Some(((hours * 60 + mins) * 60 + secs) * 1000 + ms)
}

fn strip_subtitle_markup(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_angle = false;
    let mut in_brace = false;
    for ch in s.chars() {
        match ch {
            '<' => in_angle = true,
            '>' if in_angle => in_angle = false,
            '{' => in_brace = true,
            '}' if in_brace => in_brace = false,
            _ if !in_angle && !in_brace => out.push(ch),
            _ => {}
        }
    }
    out.replace("\\N", " ")
        .replace("\\n", " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Parse `.srt` or `.vtt` subtitle text into timestamped cues.
pub fn parse_srt_or_vtt(content: &str) -> Vec<SubtitleCue> {
    let mut cues = Vec::new();
    let mut cur_range: Option<(i64, i64)> = None;
    let mut cur_lines: Vec<String> = Vec::new();

    let flush = |range: &mut Option<(i64, i64)>, lines: &mut Vec<String>, out: &mut Vec<SubtitleCue>| {
        if let Some((start_ms, end_ms)) = range.take() {
            let text = strip_subtitle_markup(&lines.join(" "));
            if !text.is_empty() {
                out.push(SubtitleCue {
                    start_ms,
                    end_ms,
                    text,
                });
            }
        }
        lines.clear();
    };

    for raw_line in content.lines() {
        let line = raw_line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() {
            flush(&mut cur_range, &mut cur_lines, &mut cues);
            continue;
        }
        if line.starts_with("WEBVTT") || line.starts_with("NOTE") {
            continue;
        }
        if let Some((a, b)) = line.split_once("-->") {
            flush(&mut cur_range, &mut cur_lines, &mut cues);
            let b_clean = b.split_whitespace().next().unwrap_or(b);
            if let (Some(s), Some(e)) = (parse_timestamp_ms(a), parse_timestamp_ms(b_clean)) {
                cur_range = Some((s, e));
            }
            continue;
        }
        if cur_range.is_some() {
            cur_lines.push(line.to_string());
        }
    }
    flush(&mut cur_range, &mut cur_lines, &mut cues);
    cues
}

/// Parse `.ass` / `.ssa` dialogue events into timestamped cues.
pub fn parse_ass_subtitles(content: &str) -> Vec<SubtitleCue> {
    let mut cues = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim().trim_start_matches('\u{feff}');
        let Some(rest) = trimmed.strip_prefix("Dialogue:") else {
            continue;
        };
        let fields: Vec<&str> = rest.splitn(10, ',').collect();
        if fields.len() < 10 {
            continue;
        }
        if let (Some(start_ms), Some(end_ms)) =
            (parse_timestamp_ms(fields[1]), parse_timestamp_ms(fields[2]))
        {
            let text = strip_subtitle_markup(fields[9]);
            if !text.is_empty() {
                cues.push(SubtitleCue {
                    start_ms,
                    end_ms,
                    text,
                });
            }
        }
    }
    cues
}

/// Group subtitle cues into embedding-sized chunks (e.g. ~350–500 chars per chunk).
pub fn chunk_subtitles(cues: &[SubtitleCue], max_chars: usize) -> Vec<(i64, i64, String)> {
    let mut chunks = Vec::new();
    let mut buf = String::new();
    let mut start_ms = 0i64;
    let mut end_ms = 0i64;

    for cue in cues {
        if buf.is_empty() {
            start_ms = cue.start_ms;
        } else if buf.len() + 1 + cue.text.len() > max_chars {
            chunks.push((start_ms, end_ms, std::mem::take(&mut buf)));
            start_ms = cue.start_ms;
        } else {
            buf.push(' ');
        }
        buf.push_str(&cue.text);
        end_ms = cue.end_ms;
    }
    if !buf.is_empty() {
        chunks.push((start_ms, end_ms, buf));
    }
    chunks
}

/// Split plain-text/code/markdown files into overlapping character chunks.
pub fn chunk_text(text: &str, max_chars: usize, overlap_chars: usize) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return Vec::new();
    }
    let step = max_chars.saturating_sub(overlap_chars).max(1);
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < chars.len() {
        let end = (pos + max_chars).min(chars.len());
        let slice: String = chars[pos..end].iter().collect();
        let trimmed = slice.trim();
        if !trimmed.is_empty() {
            out.push(trimmed.to_string());
        }
        if end == chars.len() {
            break;
        }
        pos += step;
    }
    out
}

/// Parse `~bridge fight character:"Indiana Jones" actor:"Harrison Ford"` queries.
pub fn parse_semantic_query(raw: &str) -> SemanticQuery {
    let s = raw.trim().strip_prefix('~').unwrap_or(raw.trim());
    let mut q = SemanticQuery::default();
    let mut free_terms = Vec::new();

    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        // Read token honoring quoted values like `character:"Indiana Jones"`.
        let start = i;
        let mut in_quotes = false;
        while i < bytes.len() {
            let b = bytes[i];
            if b == b'"' {
                in_quotes = !in_quotes;
                i += 1;
            } else if b.is_ascii_whitespace() && !in_quotes {
                break;
            } else {
                i += 1;
            }
        }
        let tok = &s[start..i];
        if let Some((k, v)) = tok.split_once(':') {
            let val = v.trim_matches('"').trim();
            if !val.is_empty() {
                match k.to_ascii_lowercase().as_str() {
                    "character" | "char" => {
                        q.character = Some(val.to_string());
                        continue;
                    }
                    "actor" | "cast" => {
                        q.actor = Some(val.to_string());
                        continue;
                    }
                    "kind" | "media" => {
                        q.media_kind = Some(val.to_ascii_lowercase());
                        continue;
                    }
                    _ => {}
                }
            }
        }
        free_terms.push(tok.trim_matches('"'));
    }

    q.text = free_terms.join(" ");
    q
}

/// Classify a file extension into Spec 05 media categories.
pub fn classify_media_kind(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("mp4" | "mkv" | "avi" | "mov" | "webm" | "wmv" | "m4v" | "flv" | "mts" | "m2ts") => "video",
        Some("srt" | "vtt" | "ass" | "ssa") => "subtitle",
        Some("jpg" | "jpeg" | "png" | "webp" | "bmp" | "gif" | "avif" | "heic" | "jxl") => "image",
        Some("mp3" | "wav" | "flac" | "m4a" | "ogg" | "opus" | "aac") => "audio",
        Some(
            "txt" | "md" | "rs" | "py" | "js" | "ts" | "tsx" | "json" | "toml" | "yaml" | "yml"
            | "pdf" | "docx" | "csv",
        ) => "document",
        _ => "other",
    }
}

/// Pre-scan a folder tree to estimate file counts, disk usage, and indexing ETA before opt-in.
pub fn estimate_folder_scan(
    root: &Path,
    avg_keyframes_per_video: usize,
    mrl_dims: usize,
    dtype: VectorDtype,
) -> ScanEstimate {
    let mut est = ScanEstimate {
        video_count: 0,
        subtitle_count: 0,
        image_count: 0,
        doc_count: 0,
        audio_count: 0,
        total_bytes: 0,
        est_tier1_disk_bytes: 0,
        est_tier2_disk_bytes: 0,
        est_tier3_disk_bytes: 0,
        est_tier1_secs: 0.0,
    };

    for entry in walkdir::WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
        est.total_bytes = est.total_bytes.saturating_add(size);
        match classify_media_kind(entry.path()) {
            "video" => est.video_count += 1,
            "subtitle" => est.subtitle_count += 1,
            "image" => est.image_count += 1,
            "document" => est.doc_count += 1,
            "audio" => est.audio_count += 1,
            _ => {}
        }
    }

    let bpv = dtype.bytes_per_vector(mrl_dims) as u64;
    est.est_tier1_disk_bytes =
        (est.video_count as u64 * 40_000) + (est.subtitle_count as u64 * 25_000) + (est.doc_count as u64 * 4_000);
    est.est_tier2_disk_bytes = (est.video_count as u64 * 200 + est.doc_count as u64 * 4) * bpv;
    est.est_tier3_disk_bytes =
        (est.video_count as u64 * avg_keyframes_per_video as u64 + est.image_count as u64) * bpv;
    est.est_tier1_secs = (est.video_count as f64 * 0.25)
        + (est.subtitle_count as f64 * 0.01)
        + (est.doc_count as f64 * 0.005);
    est
}

// ---------------------------------------------------------------------------
// Software IEEE-754 half-precision (`f16`) helpers (zero extra crate deps)
// ---------------------------------------------------------------------------

#[inline]
pub fn f32_to_f16_bits(val: f32) -> u16 {
    let x = val.to_bits();
    let sign = (x >> 16) & 0x8000;
    let exp = ((x >> 23) & 0xff) as i32 - 127 + 15;
    let mant = x & 0x007f_ffff;
    if exp <= 0 {
        if exp < -10 {
            return sign as u16;
        }
        let m = (mant | 0x0080_0000) >> (1 - exp);
        return (sign | ((m + 0x1000) >> 13)) as u16;
    } else if exp >= 31 {
        return (sign | 0x7c00) as u16;
    }
    (sign | ((exp as u32) << 10) | ((mant + 0x1000) >> 13)) as u16
}

#[inline]
pub fn f16_bits_to_f32(bits: u16) -> f32 {
    let sign = ((bits & 0x8000) as u32) << 16;
    let exp = ((bits >> 10) & 0x1f) as i32;
    let mant = (bits & 0x03ff) as u32;
    if exp == 0 {
        if mant == 0 {
            return f32::from_bits(sign);
        }
        let mut m = mant;
        let mut e = -14i32;
        while (m & 0x0400) == 0 {
            m <<= 1;
            e -= 1;
        }
        m &= 0x03ff;
        let out_exp = ((e + 127) as u32) << 23;
        f32::from_bits(sign | out_exp | (m << 13))
    } else if exp == 31 {
        f32::from_bits(sign | 0x7f80_0000 | (mant << 13))
    } else {
        let out_exp = ((exp - 15 + 127) as u32) << 23;
        f32::from_bits(sign | out_exp | (mant << 13))
    }
}

/// Apply Matryoshka (MRL) truncation to `target_dims` and L2-normalize.
pub fn truncate_and_normalize(vec: &[f32], target_dims: usize) -> Vec<f32> {
    let n = target_dims.min(vec.len());
    let mut out = vec[..n].to_vec();
    let norm = out.iter().map(|v| v * v).sum::<f32>().sqrt();
    if norm > 1e-12 {
        let inv = 1.0 / norm;
        for v in &mut out {
            *v *= inv;
        }
    }
    out
}

/// L2-normalized cosine similarity (falls back safely on zero vectors).
#[inline]
pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    let n = a.len().min(b.len());
    let (mut dot, mut na, mut nb) = (0.0f32, 0.0f32, 0.0f32);
    for i in 0..n {
        dot += a[i] * b[i];
        na += a[i] * a[i];
        nb += b[i] * b[i];
    }
    let denom = (na * nb).sqrt();
    if denom > 1e-12 { dot / denom } else { 0.0 }
}

/// Lazy `memmap2` quantized vector shard (`FXVS` format).
pub struct VectorShard {
    pub path: PathBuf,
    pub dims: usize,
    pub dtype: VectorDtype,
    pub count: usize,
    mmap: Option<Mmap>,
}

impl VectorShard {
    /// Write a slice of L2-normalized vectors into a quantized `FXVS` shard file on disk.
    pub fn write_shard(
        path: &Path,
        dims: usize,
        dtype: VectorDtype,
        vectors: &[Vec<f32>],
    ) -> Result<u64> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
        let count = vectors.len() as u64;
        let mut header = [0u8; SHARD_HEADER_BYTES];
        header[0..4].copy_from_slice(SHARD_MAGIC);
        header[4..8].copy_from_slice(&SHARD_VERSION.to_le_bytes());
        header[8..12].copy_from_slice(&(dims as u32).to_le_bytes());
        header[12] = dtype.code();
        header[16..24].copy_from_slice(&count.to_le_bytes());
        f.write_all(&header)?;

        let mut i8_buf = vec![0u8; dims];
        let mut f16_buf = vec![0u8; dims * 2];
        for raw in vectors {
            let v = truncate_and_normalize(raw, dims);
            let mut padded = vec![0.0f32; dims];
            padded[..v.len()].copy_from_slice(&v);
            match dtype {
                VectorDtype::Int8 => {
                    let max_abs = padded
                        .iter()
                        .map(|x| x.abs())
                        .fold(0.0f32, f32::max);
                    let scale = if max_abs > 1e-12 { max_abs / 127.0 } else { 1.0 };
                    f.write_all(&scale.to_le_bytes())?;
                    for (dst, &val) in i8_buf.iter_mut().zip(&padded) {
                        *dst = (val / scale).round().clamp(-127.0, 127.0) as i8 as u8;
                    }
                    f.write_all(&i8_buf)?;
                }
                VectorDtype::F16 => {
                    for (i, &val) in padded.iter().enumerate() {
                        let bits = f32_to_f16_bits(val).to_le_bytes();
                        f16_buf[i * 2] = bits[0];
                        f16_buf[i * 2 + 1] = bits[1];
                    }
                    f.write_all(&f16_buf)?;
                }
                VectorDtype::F32 => {
                    for &val in &padded {
                        f.write_all(&val.to_le_bytes())?;
                    }
                }
            }
        }
        f.flush()?;
        Ok(std::fs::metadata(path)?.len())
    }

    /// Open a shard lazily via `memmap2` (zero upfront heap copy).
    pub fn open_mmap(path: &Path) -> Result<Self> {
        let file = std::fs::File::open(path)?;
        let mmap = unsafe { Mmap::map(&file)? };
        if mmap.len() < SHARD_HEADER_BYTES || &mmap[0..4] != SHARD_MAGIC {
            anyhow::bail!("Invalid FXVS vector shard header: {}", path.display());
        }
        let version = u32::from_le_bytes(mmap[4..8].try_into().unwrap());
        if version != SHARD_VERSION {
            anyhow::bail!("Unsupported FXVS version {version}");
        }
        let dims = u32::from_le_bytes(mmap[8..12].try_into().unwrap()) as usize;
        let dtype = VectorDtype::from_code(mmap[12])
            .context("Unknown vector shard dtype code")?;
        let count = u64::from_le_bytes(mmap[16..24].try_into().unwrap()) as usize;
        Ok(Self {
            path: path.to_path_buf(),
            dims,
            dtype,
            count,
            mmap: Some(mmap),
        })
    }

    /// Release the memory mapping to return RAM immediately on idle timeout.
    pub fn release(&mut self) {
        self.mmap = None;
    }

    pub fn is_mapped(&self) -> bool {
        self.mmap.is_some()
    }

    /// Score a normalized query vector against every vector in the shard and return top-`k`
    /// `(slot_index, cosine_score)` pairs.
    pub fn search_top_k(&self, query: &[f32], top_k: usize) -> Result<Vec<(usize, f32)>> {
        let Some(mmap) = self.mmap.as_ref() else {
            anyhow::bail!("VectorShard is released; reopen mmap before searching");
        };
        if self.count == 0 || top_k == 0 {
            return Ok(Vec::new());
        }
        let q = truncate_and_normalize(query, self.dims);
        let stride = self.dtype.bytes_per_vector(self.dims);
        let data = &mmap[SHARD_HEADER_BYTES..];

        let score_slot = |idx: usize| -> f32 {
            let off = idx * stride;
            if off + stride > data.len() {
                return 0.0;
            }
            let row = &data[off..off + stride];
            match self.dtype {
                VectorDtype::Int8 => {
                    let scale = f32::from_le_bytes(row[0..4].try_into().unwrap());
                    let qvals = &row[4..];
                    let mut dot = 0.0f32;
                    for i in 0..q.len() {
                        dot += (qvals[i] as i8 as f32) * q[i];
                    }
                    dot * scale
                }
                VectorDtype::F16 => {
                    let mut dot = 0.0f32;
                    for i in 0..q.len() {
                        let bits = u16::from_le_bytes([row[i * 2], row[i * 2 + 1]]);
                        dot += f16_bits_to_f32(bits) * q[i];
                    }
                    dot
                }
                VectorDtype::F32 => {
                    let mut dot = 0.0f32;
                    for i in 0..q.len() {
                        let val = f32::from_le_bytes(row[i * 4..i * 4 + 4].try_into().unwrap());
                        dot += val * q[i];
                    }
                    dot
                }
            }
        };

        let mut scored: Vec<(usize, f32)> = if self.count >= 4096 {
            (0..self.count)
                .into_par_iter()
                .map(|i| (i, score_slot(i)))
                .collect()
        } else {
            (0..self.count).map(|i| (i, score_slot(i))).collect()
        };

        let k = top_k.min(scored.len());
        scored.select_nth_unstable_by(k - 1, |a, b| b.1.total_cmp(&a.1));
        scored.truncate(k);
        scored.sort_by(|a, b| b.1.total_cmp(&a.1));
        Ok(scored)
    }
}

/// Reciprocal Rank Fusion (`RRF`) combining BM25 FTS5 hits and vector cosine hits.
pub fn reciprocal_rank_fusion(
    fts_ranks: &[(i64, f32)],
    vec_ranks: &[(i64, f32)],
    k: f32,
    top_n: usize,
) -> Vec<(i64, f32)> {
    let mut scores: HashMap<i64, f32> = HashMap::new();
    for (rank, &(chunk_id, _)) in fts_ranks.iter().enumerate() {
        *scores.entry(chunk_id).or_insert(0.0) += 1.0 / (k + rank as f32 + 1.0);
    }
    for (rank, &(chunk_id, _)) in vec_ranks.iter().enumerate() {
        *scores.entry(chunk_id).or_insert(0.0) += 1.0 / (k + rank as f32 + 1.0);
    }
    let mut merged: Vec<(i64, f32)> = scores.into_iter().collect();
    merged.sort_by(|a, b| b.1.total_cmp(&a.1));
    merged.truncate(top_n);
    merged
}

/// SQLite + FTS5 persistent store for Spec 05 Tier 1–4 indexing & IMDb X-Ray appearances.
pub struct SemanticDb {
    conn: Connection,
}

impl SemanticDb {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        let db = Self { conn };
        db.init_schema()?;
        Ok(db)
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        let db = Self { conn };
        db.init_schema()?;
        Ok(db)
    }

    fn init_schema(&self) -> Result<()> {
        self.conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;

             CREATE TABLE IF NOT EXISTS allowlist_folders (
                 path TEXT PRIMARY KEY,
                 enabled INTEGER NOT NULL DEFAULT 1,
                 max_tier INTEGER NOT NULL DEFAULT 3,
                 added_at INTEGER NOT NULL
             );

             CREATE TABLE IF NOT EXISTS indexed_files (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 path TEXT UNIQUE NOT NULL,
                 file_size INTEGER NOT NULL,
                 mtime_ns INTEGER NOT NULL,
                 fast_hash TEXT NOT NULL,
                 title TEXT NOT NULL,
                 year INTEGER,
                 codec TEXT,
                 width INTEGER,
                 height INTEGER,
                 duration_ms INTEGER,
                 media_kind TEXT NOT NULL,
                 has_subtitles INTEGER NOT NULL DEFAULT 0,
                 tier_mask INTEGER NOT NULL DEFAULT 1,
                 updated_at INTEGER NOT NULL
             );

             CREATE INDEX IF NOT EXISTS idx_files_fingerprint
                 ON indexed_files(file_size, mtime_ns, fast_hash);

             CREATE TABLE IF NOT EXISTS chunks (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 file_id INTEGER NOT NULL REFERENCES indexed_files(id) ON DELETE CASCADE,
                 chunk_index INTEGER NOT NULL,
                 modality TEXT NOT NULL,
                 start_ms INTEGER NOT NULL DEFAULT 0,
                 end_ms INTEGER NOT NULL DEFAULT 0,
                 text TEXT NOT NULL
             );

             CREATE INDEX IF NOT EXISTS idx_chunks_file ON chunks(file_id);

             CREATE VIRTUAL TABLE IF NOT EXISTS files_fts USING fts5(
                 title,
                 path,
                 text,
                 tokenize='porter unicode61'
             );

             CREATE TABLE IF NOT EXISTS embeddings_meta (
                 chunk_id INTEGER PRIMARY KEY REFERENCES chunks(id) ON DELETE CASCADE,
                 model_id TEXT NOT NULL,
                 shard_id TEXT NOT NULL,
                 slot_index INTEGER NOT NULL,
                 dims INTEGER NOT NULL,
                 dtype TEXT NOT NULL
             );

             CREATE TABLE IF NOT EXISTS xray_cast_roster (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 file_id INTEGER NOT NULL REFERENCES indexed_files(id) ON DELETE CASCADE,
                 actor_name TEXT NOT NULL,
                 character_name TEXT NOT NULL,
                 headshot_path TEXT
             );

             CREATE TABLE IF NOT EXISTS xray_clusters (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 file_id INTEGER NOT NULL REFERENCES indexed_files(id) ON DELETE CASCADE,
                 label TEXT NOT NULL,
                 actor_name TEXT,
                 character_name TEXT,
                 sample_count INTEGER NOT NULL DEFAULT 0,
                 centroid_blob BLOB
             );

             CREATE TABLE IF NOT EXISTS xray_appearances (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 file_id INTEGER NOT NULL REFERENCES indexed_files(id) ON DELETE CASCADE,
                 cluster_id INTEGER NOT NULL DEFAULT 0,
                 character TEXT NOT NULL,
                 actor TEXT NOT NULL,
                 start_ms INTEGER NOT NULL,
                 end_ms INTEGER NOT NULL,
                 source TEXT NOT NULL,
                 confidence REAL NOT NULL
             );

             CREATE INDEX IF NOT EXISTS idx_xray_file ON xray_appearances(file_id);
             CREATE INDEX IF NOT EXISTS idx_xray_character ON xray_appearances(character);
             CREATE INDEX IF NOT EXISTS idx_xray_actor ON xray_appearances(actor);",
        )?;
        Ok(())
    }

    /// Check whether a file needs re-indexing under the `(file_size, mtime_ns, fast_hash)` key.
    pub fn needs_reindex(&self, path: &str, file_size: u64, mtime_ns: i64, fast_hash: u64) -> Result<bool> {
        let hash_hex = format!("{fast_hash:016x}");
        let existing: Option<(u64, i64, String)> = self
            .conn
            .query_row(
                "SELECT file_size, mtime_ns, fast_hash FROM indexed_files WHERE path = ?1",
                params![path],
                |r| Ok((r.get::<_, i64>(0)? as u64, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        Ok(match existing {
            Some((sz, mt, h)) => !(sz == file_size && mt == mtime_ns && h == hash_hex),
            None => true,
        })
    }

    /// Insert or update an indexed file record, returning its `file_id`.
    pub fn upsert_file(&self, input: &IndexedFileInput) -> Result<i64> {
        let hash_hex = format!("{:016x}", input.fast_hash);
        let now = chrono::Utc::now().timestamp();
        self.conn.execute(
            "INSERT INTO indexed_files (
                path, file_size, mtime_ns, fast_hash, title, year, codec,
                width, height, duration_ms, media_kind, has_subtitles, tier_mask, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
             ON CONFLICT(path) DO UPDATE SET
                file_size=excluded.file_size,
                mtime_ns=excluded.mtime_ns,
                fast_hash=excluded.fast_hash,
                title=excluded.title,
                year=excluded.year,
                codec=excluded.codec,
                width=excluded.width,
                height=excluded.height,
                duration_ms=excluded.duration_ms,
                media_kind=excluded.media_kind,
                has_subtitles=excluded.has_subtitles,
                tier_mask=(indexed_files.tier_mask | excluded.tier_mask),
                updated_at=excluded.updated_at",
            params![
                input.path,
                input.file_size as i64,
                input.mtime_ns,
                hash_hex,
                input.title,
                input.year,
                input.codec,
                input.width.map(|v| v as i64),
                input.height.map(|v| v as i64),
                input.duration_ms,
                input.media_kind,
                i64::from(input.has_subtitles),
                input.tier_mask,
                now,
            ],
        )?;
        let id: i64 = self.conn.query_row(
            "SELECT id FROM indexed_files WHERE path = ?1",
            params![input.path],
            |r| r.get(0),
        )?;
        Ok(id)
    }

    /// Replace all text/subtitle chunks for `file_id` and keep `files_fts` synchronized.
    pub fn replace_chunks(
        &mut self,
        file_id: i64,
        title: &str,
        path: &str,
        modality: &str,
        chunks: &[(i64, i64, String)],
    ) -> Result<Vec<i64>> {
        let tx = self.conn.transaction()?;
        // Remove previous FTS entries linked to this file's chunks.
        tx.execute(
            "DELETE FROM files_fts WHERE rowid IN (SELECT id FROM chunks WHERE file_id = ?1)",
            params![file_id],
        )?;
        tx.execute("DELETE FROM chunks WHERE file_id = ?1", params![file_id])?;

        let mut ids = Vec::with_capacity(chunks.len());
        {
            let mut ins_chunk = tx.prepare(
                "INSERT INTO chunks (file_id, chunk_index, modality, start_ms, end_ms, text)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            let mut ins_fts = tx.prepare(
                "INSERT INTO files_fts (rowid, title, path, text) VALUES (?1, ?2, ?3, ?4)",
            )?;
            for (idx, (start_ms, end_ms, text)) in chunks.iter().enumerate() {
                ins_chunk.execute(params![file_id, idx as i64, modality, start_ms, end_ms, text])?;
                let cid = tx.last_insert_rowid();
                ins_fts.execute(params![cid, title, path, text])?;
                ids.push(cid);
            }
        }
        tx.commit()?;
        Ok(ids)
    }

    /// Persist X-Ray appearance spans for `file_id` (replaces previous run for that file).
    pub fn replace_xray_appearances(
        &mut self,
        file_id: i64,
        appearances: &[(i64, String, String, i64, i64, String, f32)],
    ) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "DELETE FROM xray_appearances WHERE file_id = ?1",
            params![file_id],
        )?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO xray_appearances (file_id, cluster_id, character, actor, start_ms, end_ms, source, confidence)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            )?;
            for (cluster_id, character, actor, start_ms, end_ms, source, conf) in appearances {
                stmt.execute(params![
                    file_id, cluster_id, character, actor, start_ms, end_ms, source, conf
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Load X-Ray appearances for a specific media path (lazy, called when previewing a video).
    pub fn get_xray_appearances_for_path(&self, path: &str) -> Result<Vec<XrayAppearance>> {
        let mut stmt = self.conn.prepare(
            "SELECT a.id, a.file_id, f.path, a.cluster_id, a.character, a.actor,
                    a.start_ms, a.end_ms, a.source, a.confidence
             FROM xray_appearances a
             JOIN indexed_files f ON f.id = a.file_id
             WHERE f.path = ?1
             ORDER BY a.start_ms ASC",
        )?;
        let rows = stmt.query_map(params![path], |r| {
            Ok(XrayAppearance {
                id: r.get(0)?,
                file_id: r.get(1)?,
                path: r.get(2)?,
                cluster_id: r.get(3)?,
                character: r.get(4)?,
                actor: r.get(5)?,
                start_ms: r.get(6)?,
                end_ms: r.get(7)?,
                source: r.get(8)?,
                confidence: r.get::<_, f64>(9)? as f32,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(Into::into)
    }

    /// Rename a face cluster offline and propagate across all appearances belonging to it.
    pub fn rename_cluster(&self, cluster_id: i64, character: &str, actor: &str) -> Result<usize> {
        let updated = self.conn.execute(
            "UPDATE xray_appearances SET character = ?1, actor = ?2, source = 'manual'
             WHERE cluster_id = ?3",
            params![character, actor, cluster_id],
        )?;
        let _ = self.conn.execute(
            "UPDATE xray_clusters SET character_name = ?1, actor_name = ?2, label = ?1
             WHERE id = ?3",
            params![character, actor, cluster_id],
        );
        Ok(updated)
    }

    /// Tier 1 BM25 FTS5 query with optional X-Ray character/actor filter (`~bridge fight character:"Indiana Jones"`).
    pub fn search_fts(&self, query: &SemanticQuery, limit: usize) -> Result<Vec<SemanticHit>> {
        let fts_match = build_fts_match_expr(&query.text);
        let mut results = Vec::new();

        if !fts_match.is_empty() {
            let sql = "SELECT f.id, c.id, f.path, f.title, c.start_ms, c.end_ms, c.text,
                              -bm25(files_fts) AS score
                       FROM files_fts
                       JOIN chunks c ON c.id = files_fts.rowid
                       JOIN indexed_files f ON f.id = c.file_id
                       WHERE files_fts MATCH ?1
                         AND (?2 IS NULL OR f.media_kind = ?2)
                       ORDER BY bm25(files_fts) ASC
                       LIMIT ?3";
            let mut stmt = self.conn.prepare(sql)?;
            let rows = stmt.query_map(
                params![fts_match, query.media_kind, (limit * 3) as i64],
                |r| {
                    Ok(SemanticHit {
                        file_id: r.get(0)?,
                        chunk_id: r.get(1)?,
                        path: r.get(2)?,
                        title: r.get(3)?,
                        start_ms: r.get(4)?,
                        end_ms: r.get(5)?,
                        snippet: r.get(6)?,
                        score: r.get::<_, f64>(7)? as f32,
                        matched_characters: Vec::new(),
                    })
                },
            )?;
            for row in rows {
                let mut hit = row?;
                if let Some(ref ch) = query.character {
                    let ok = self.file_has_character_near(
                        hit.file_id,
                        ch,
                        query.actor.as_deref(),
                        hit.start_ms,
                        hit.end_ms,
                    )?;
                    if !ok {
                        continue;
                    }
                    hit.matched_characters.push(ch.clone());
                } else if let Some(ref act) = query.actor {
                    let ok = self.file_has_character_near(
                        hit.file_id,
                        "",
                        Some(act),
                        hit.start_ms,
                        hit.end_ms,
                    )?;
                    if !ok {
                        continue;
                    }
                }
                results.push(hit);
                if results.len() >= limit {
                    break;
                }
            }
            return Ok(results);
        }

        // Character/actor-only X-Ray query (`~character:"Indiana Jones"`).
        if query.character.is_some() || query.actor.is_some() {
            let char_pat = format!("%{}%", query.character.as_deref().unwrap_or(""));
            let actor_pat = format!("%{}%", query.actor.as_deref().unwrap_or(""));
            let mut stmt = self.conn.prepare(
                "SELECT f.id, a.id, f.path, f.title, a.start_ms, a.end_ms,
                        a.character || ' (' || a.actor || ')', a.confidence, a.character
                 FROM xray_appearances a
                 JOIN indexed_files f ON f.id = a.file_id
                 WHERE a.character LIKE ?1 AND a.actor LIKE ?2
                 ORDER BY a.confidence DESC, a.start_ms ASC
                 LIMIT ?3",
            )?;
            let rows = stmt.query_map(params![char_pat, actor_pat, limit as i64], |r| {
                Ok(SemanticHit {
                    file_id: r.get(0)?,
                    chunk_id: r.get(1)?,
                    path: r.get(2)?,
                    title: r.get(3)?,
                    start_ms: r.get(4)?,
                    end_ms: r.get(5)?,
                    snippet: r.get(6)?,
                    score: r.get::<_, f64>(7)? as f32,
                    matched_characters: vec![r.get(8)?],
                })
            })?;
            for r in rows {
                results.push(r?);
            }
        }
        Ok(results)
    }

    fn file_has_character_near(
        &self,
        file_id: i64,
        character: &str,
        actor: Option<&str>,
        start_ms: i64,
        end_ms: i64,
    ) -> Result<bool> {
        let char_pat = format!("%{character}%");
        let actor_pat = format!("%{}%", actor.unwrap_or(""));
        let window_pad = 15_000i64;
        let found: Option<i64> = self
            .conn
            .query_row(
                "SELECT 1 FROM xray_appearances
                 WHERE file_id = ?1
                   AND character LIKE ?2
                   AND actor LIKE ?3
                   AND (
                       (?4 = 0 AND ?5 = 0)
                       OR (end_ms >= ?4 - ?6 AND start_ms <= ?5 + ?6)
                   )
                 LIMIT 1",
                params![file_id, char_pat, actor_pat, start_ms, end_ms, window_pad],
                |r| r.get(0),
            )
            .optional()?;
        Ok(found.is_some())
    }

    pub fn counts(&self) -> Result<(usize, usize, usize)> {
        let files: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM indexed_files", [], |r| r.get(0))?;
        let chunks: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM chunks", [], |r| r.get(0))?;
        let apps: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM xray_appearances", [], |r| r.get(0))?;
        Ok((files as usize, chunks as usize, apps as usize))
    }
}

fn build_fts_match_expr(text: &str) -> String {
    text.split_whitespace()
        .map(|w| {
            let clean: String = w
                .chars()
                .filter(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            clean
        })
        .filter(|w| !w.is_empty())
        .map(|w| format!("\"{w}\"*"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Format milliseconds into `HH:MM:SS` or `MM:SS`.
pub fn format_timestamp_ms(ms: i64) -> String {
    let total_secs = (ms.max(0)) / 1000;
    let h = total_secs / 3600;
    let m = (total_secs % 3600) / 60;
    let s = total_secs % 60;
    if h > 0 {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

/// Fuse FTS5 lexical hits and vector similarity hits using Reciprocal Rank Fusion (RRF).
///
/// `score(id) = sum(1.0 / (k + rank))` (1-indexed ranks), sorted descending by score.
pub fn fuse_rrf_scores(fts_ids: &[i64], vec_ids: &[(i64, f32)], k: f32) -> Vec<(i64, f32)> {
    let k = k.max(1.0);
    let mut scores: std::collections::HashMap<i64, f32> = std::collections::HashMap::new();
    for (rank, &id) in fts_ids.iter().enumerate() {
        *scores.entry(id).or_insert(0.0) += 1.0 / (k + (rank as f32) + 1.0);
    }
    for (rank, &(id, _sim)) in vec_ids.iter().enumerate() {
        *scores.entry(id).or_insert(0.0) += 1.0 / (k + (rank as f32) + 1.0);
    }
    let mut out: Vec<(i64, f32)> = scores.into_iter().collect();
    out.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_media_title_year() {
        let p = parse_media_title_year("Indiana.Jones.and.the.Raiders.1981.1080p.BluRay.x265.mkv");
        assert_eq!(p.title, "Indiana Jones and the Raiders");
        assert_eq!(p.year, Some(1981));
        assert_eq!(p.resolution.as_deref(), Some("1080P"));
        assert_eq!(p.codec.as_deref(), Some("X265"));
    }

    #[test]
    fn test_parse_subtitles_and_chunking() {
        let srt = "1\n00:00:01,200 --> 00:00:04,500\n<i>Get to the bridge!</i>\n\n2\n00:00:05,000 --> 00:00:08,100\nHurry up, Indy!\n";
        let cues = parse_srt_or_vtt(srt);
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0].start_ms, 1200);
        assert_eq!(cues[0].text, "Get to the bridge!");
        let chunks = chunk_subtitles(&cues, 100);
        assert_eq!(chunks.len(), 1);
        assert!(chunks[0].2.contains("bridge"));

        let ass = "Dialogue: 0,0:01:02.50,0:01:05.00,Default,,0,0,0,,{\\i1}Run!{\\i0}\\NNow!";
        let ass_cues = parse_ass_subtitles(ass);
        assert_eq!(ass_cues.len(), 1);
        assert_eq!(ass_cues[0].start_ms, 62_500);
        assert_eq!(ass_cues[0].text, "Run! Now!");
    }

    #[test]
    fn test_semantic_query_parser() {
        let q = parse_semantic_query("~bridge fight character:\"Indiana Jones\" actor:\"Harrison Ford\"");
        assert_eq!(q.text, "bridge fight");
        assert_eq!(q.character.as_deref(), Some("Indiana Jones"));
        assert_eq!(q.actor.as_deref(), Some("Harrison Ford"));
    }

    #[test]
    fn test_semantic_db_fts_and_xray_roundtrip() {
        let mut db = SemanticDb::open_in_memory().unwrap();
        let fid = db
            .upsert_file(&IndexedFileInput {
                path: r"E:\Movies\Raiders.1981.mkv".into(),
                file_size: 4_000_000_000,
                mtime_ns: 123456,
                fast_hash: 0xdeadbeef_cafebabe,
                title: "Raiders".into(),
                year: Some(1981),
                codec: Some("X265".into()),
                width: Some(1920),
                height: Some(1080),
                duration_ms: Some(6_900_000),
                media_kind: "video".into(),
                has_subtitles: true,
                tier_mask: 1,
            })
            .unwrap();
        assert!(!db.needs_reindex(r"E:\Movies\Raiders.1981.mkv", 4_000_000_000, 123456, 0xdeadbeef_cafebabe).unwrap());
        assert!(db.needs_reindex(r"E:\Movies\Raiders.1981.mkv", 4_000_000_001, 123456, 0xdeadbeef_cafebabe).unwrap());

        db.replace_chunks(
            fid,
            "Raiders",
            r"E:\Movies\Raiders.1981.mkv",
            "subtitle",
            &[
                (250_000, 260_000, "Rope bridge fight over the canyon".into()),
                (900_000, 910_000, "Quiet museum lecture".into()),
            ],
        )
        .unwrap();

        db.replace_xray_appearances(
            fid,
            &[(
                7,
                "Indiana Jones".into(),
                "Harrison Ford".into(),
                245_000,
                290_000,
                "auto".into(),
                0.88,
            )],
        )
        .unwrap();

        let q = parse_semantic_query("~bridge fight character:\"Indiana Jones\"");
        let hits = db.search_fts(&q, 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].start_ms, 250_000);
        assert_eq!(hits[0].matched_characters, vec!["Indiana Jones".to_string()]);
    }

    #[test]
    fn test_vector_shard_mmap_and_release() {
        let dir = tempfile::tempdir().unwrap();
        let shard_path = dir.path().join("test.fxvs");
        let vecs = vec![
            vec![1.0, 0.0, 0.0, 0.0],
            vec![0.0, 1.0, 0.0, 0.0],
            vec![0.7, 0.7, 0.0, 0.0],
        ];
        for dtype in [VectorDtype::Int8, VectorDtype::F16, VectorDtype::F32] {
            VectorShard::write_shard(&shard_path, 4, dtype, &vecs).unwrap();
            let mut shard = VectorShard::open_mmap(&shard_path).unwrap();
            assert!(shard.is_mapped());
            let hits = shard.search_top_k(&[0.9, 0.1, 0.0, 0.0], 2).unwrap();
            assert_eq!(hits[0].0, 0);
            assert!(hits[0].1 > 0.9);
            shard.release();
            assert!(!shard.is_mapped());
        }
    }

    #[test]
    fn test_fuse_rrf_scores_rewards_dual_modality_hits() {
        let fts = [10i64, 20, 30];
        let vec_hits = [(30i64, 0.95), (40, 0.80), (10, 0.70)];
        let fused = fuse_rrf_scores(&fts, &vec_hits, 60.0);
        // Item 10 (#1 FTS, #3 vec) and 30 (#3 FTS, #1 vec) tie at the top ahead of single-modality hits 20 & 40.
        assert!(fused[0].0 == 10 || fused[0].0 == 30);
        assert!(fused[1].0 == 10 || fused[1].0 == 30);
        assert!(fused[0].1 > fused[2].1);
        assert_eq!(fused.len(), 4);
    }
}
