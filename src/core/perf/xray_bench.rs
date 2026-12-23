//! Spec 05 Rust-native performance benchmarks (`#[ignore]` so normal `cargo test` stays instant).
//!
//! Run with:
//! `cargo test --release --lib core::perf::xray_bench -- --ignored --nocapture`

#[cfg(test)]
mod tests {
    use crate::core::model_registry::{detect_hardware_profile, recommend_tier, VectorDtype};
    use crate::core::semantic_db::{
        chunk_subtitles, chunk_text, fast_fingerprint_64, parse_semantic_query, parse_srt_or_vtt,
        reciprocal_rank_fusion, IndexedFileInput, SemanticDb, VectorShard,
    };
    use crate::core::xray_indexer::{
        cluster_faces, index_file_tier1, merge_timestamp_spans, warp_face_112x112,
        FaceObservation, ARCFACE_REF_5PT,
    };
    use crate::core::xray_runtime::{extract_scene_keyframes, probe_media, DetectedFace};
    use std::hint::black_box;
    use std::time::Instant;

    fn synth_vec(dims: usize, seed: u64) -> Vec<f32> {
        let mut s = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let mut v = Vec::with_capacity(dims);
        let mut norm_sq = 0.0f32;
        for _ in 0..dims {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let x = ((s >> 32) as u32 as f32 / (u32::MAX as f32)) * 2.0 - 1.0;
            norm_sq += x * x;
            v.push(x);
        }
        let inv = 1.0 / norm_sq.sqrt().max(1e-12);
        for x in &mut v {
            *x *= inv;
        }
        v
    }

    #[test]
    #[ignore]
    fn bench_xray_rust_engine() {
        println!("\n=== SPEC 05 X-RAY & SEMANTIC SEARCH — RUST ENGINE BENCHMARK ===");

        // 0. Hardware probe & tier selection
        let t0 = Instant::now();
        let hw = detect_hardware_profile();
        let rec = recommend_tier(&hw);
        println!(
            "[HW] probe={:.2}ms cores={} avx2={} avx512={} ram={}MB gpus={:?} => {:?} ({}-d {:?}, {} B/vec)",
            t0.elapsed().as_secs_f64() * 1000.0,
            hw.cpu_logical_cores,
            hw.has_avx2,
            hw.has_avx512f,
            hw.total_ram_mb,
            hw.gpus
                .iter()
                .map(|g| format!("{}:{}MB(iGPU={})", g.name, g.dedicated_vram_mb, g.is_integrated))
                .collect::<Vec<_>>(),
            rec.tier,
            rec.mrl_dims,
            rec.vector_dtype,
            rec.bytes_per_vector
        );

        let tmp = tempfile::tempdir().unwrap();

        // 1. fast_fingerprint_64 across file sizes
        println!("\n[1] fast_fingerprint_64 (sampled BLAKE3 64KB x3)");
        for &(label, bytes) in &[
            ("1KB", 1024usize),
            ("64KB", 64 * 1024),
            ("1MB", 1024 * 1024),
            ("10MB", 10 * 1024 * 1024),
            ("100MB", 100 * 1024 * 1024),
        ] {
            let p = tmp.path().join(format!("fp_{label}.bin"));
            std::fs::write(&p, vec![0x5Au8; bytes]).unwrap();
            let iters = if bytes >= 10 * 1024 * 1024 { 20 } else { 50 };
            let t = Instant::now();
            for _ in 0..iters {
                black_box(fast_fingerprint_64(&p).unwrap());
            }
            let ms = (t.elapsed().as_secs_f64() * 1000.0) / iters as f64;
            println!("  {label:>6}: {ms:.3} ms/file (iters={iters})");
        }

        // 2. Subtitle parsing + chunking
        println!("\n[2] Subtitle parse + chunk (.srt)");
        let mut big_srt = String::new();
        for i in 0..2000 {
            let s = i * 3;
            let e = s + 2;
            big_srt.push_str(&format!(
                "{}\n{:02}:{:02}:{:02},000 --> {:02}:{:02}:{:02},500\nIndiana Jones crosses the rope bridge during scene {i}.\n\n",
                i + 1,
                s / 3600,
                (s % 3600) / 60,
                s % 60,
                e / 3600,
                (e % 3600) / 60,
                e % 60
            ));
        }
        let t = Instant::now();
        let cues = parse_srt_or_vtt(&big_srt);
        let d_parse = t.elapsed().as_secs_f64() * 1000.0;
        let t2 = Instant::now();
        let chunks = chunk_subtitles(&cues, 450);
        let d_chunk = t2.elapsed().as_secs_f64() * 1000.0;
        println!(
            "  2000 cues ({:.1} KB): parse={d_parse:.3}ms chunk={d_chunk:.3}ms -> {} chunks",
            big_srt.len() as f64 / 1024.0,
            chunks.len()
        );

        let big_doc = "fn main() { println!(\"semantic search test document\"); }\n".repeat(20_000);
        let t_doc = Instant::now();
        let doc_chunks = chunk_text(&big_doc, 1000, 120);
        println!(
            "  doc ({:.2} MB): chunk_text={:.3}ms -> {} chunks",
            big_doc.len() as f64 / (1024.0 * 1024.0),
            t_doc.elapsed().as_secs_f64() * 1000.0,
            doc_chunks.len()
        );

        // 3. SQLite FTS5 indexing & BM25 query latency
        println!("\n[3] SQLite FTS5 Indexing & Query Latency");
        for &n_files in &[100usize, 1000usize] {
            let db_path = tmp.path().join(format!("sem_{n_files}.db"));
            let mut db = SemanticDb::open(&db_path).unwrap();
            let t_ins = Instant::now();
            for i in 0..n_files {
                let fid = db
                    .upsert_file(&IndexedFileInput {
                        path: format!(r"E:\Movies\Movie_{i:04}.2025.1080p.mkv"),
                        file_size: 4_000_000_000,
                        mtime_ns: 1000 + i as i64,
                        fast_hash: i as u64,
                        title: format!("Movie {i:04}"),
                        year: Some(2025),
                        codec: Some("X265".into()),
                        width: Some(1920),
                        height: Some(1080),
                        duration_ms: Some(5_400_000),
                        media_kind: "video".into(),
                        has_subtitles: true,
                        tier_mask: 1,
                    })
                    .unwrap();
                let mut rows = Vec::with_capacity(20);
                for c in 0..20 {
                    let txt = if (i + c) % 17 == 0 {
                        format!("Rope bridge fight explosion canyon scene {c} movie {i}")
                    } else {
                        format!("Quiet dialogue in the library room chapter {c} movie {i}")
                    };
                    rows.push(((c * 60_000) as i64, (c * 60_000 + 30_000) as i64, txt));
                }
                db.replace_chunks(
                    fid,
                    &format!("Movie {i:04}"),
                    &format!(r"E:\Movies\Movie_{i:04}.2025.1080p.mkv"),
                    "subtitle",
                    &rows,
                )
                .unwrap();
                if i % 5 == 0 {
                    db.replace_xray_appearances(
                        fid,
                        &[(
                            1,
                            "Indiana Jones".into(),
                            "Harrison Ford".into(),
                            120_000,
                            360_000,
                            "auto".into(),
                            0.91,
                        )],
                    )
                    .unwrap();
                }
            }
            let ins_ms = t_ins.elapsed().as_secs_f64() * 1000.0;
            let db_bytes = std::fs::metadata(&db_path).map(|m| m.len()).unwrap_or(0);

            let q1 = parse_semantic_query("~bridge fight");
            let q2 = parse_semantic_query("~bridge fight character:\"Indiana Jones\"");
            let mut lats1 = Vec::with_capacity(50);
            let mut lats2 = Vec::with_capacity(50);
            let mut hits1 = 0;
            let mut hits2 = 0;
            for _ in 0..50 {
                let tq = Instant::now();
                hits1 = db.search_fts(&q1, 20).unwrap().len();
                lats1.push(tq.elapsed().as_secs_f64() * 1000.0);
                let tq2 = Instant::now();
                hits2 = db.search_fts(&q2, 20).unwrap().len();
                lats2.push(tq2.elapsed().as_secs_f64() * 1000.0);
            }
            lats1.sort_by(|a, b| a.total_cmp(b));
            lats2.sort_by(|a, b| a.total_cmp(b));
            println!(
                "  {n_files} files ({} chunks): insert={ins_ms:.1}ms db={:.2}MB | q1(p50={:.3}ms p95={:.3}ms hits={hits1}) | q2+xray(p50={:.3}ms p95={:.3}ms hits={hits2})",
                n_files * 20,
                db_bytes as f64 / (1024.0 * 1024.0),
                lats1[25],
                lats1[47],
                lats2[25],
                lats2[47]
            );
        }

        // 4. memmap2 VectorShard across MRL dims x dtypes x counts
        println!("\n[4] VectorShard (memmap2) Write / Open / Top-20 Search");
        let base_vecs_50k: Vec<Vec<f32>> = (0..50_000).map(|i| synth_vec(768, i as u64 + 1)).collect();
        let query = synth_vec(768, 999_999);
        for &count in &[10_000usize, 50_000usize] {
            for &dims in &[128usize, 256usize, 512usize, 768usize] {
                for dtype in [VectorDtype::Int8, VectorDtype::F16, VectorDtype::F32] {
                    let sp = tmp.path().join(format!("shard_{count}_{dims}_{dtype:?}.fxvs"));
                    let tw = Instant::now();
                    let sz = VectorShard::write_shard(&sp, dims, dtype, &base_vecs_50k[..count]).unwrap();
                    let w_ms = tw.elapsed().as_secs_f64() * 1000.0;

                    let to = Instant::now();
                    let mut shard = VectorShard::open_mmap(&sp).unwrap();
                    let o_ms = to.elapsed().as_secs_f64() * 1000.0;

                    // Warmup + 10 timed queries
                    let _ = shard.search_top_k(&query, 20).unwrap();
                    let mut q_ms = Vec::with_capacity(10);
                    for _ in 0..10 {
                        let tq = Instant::now();
                        black_box(shard.search_top_k(&query, 20).unwrap());
                        q_ms.push(tq.elapsed().as_secs_f64() * 1000.0);
                    }
                    q_ms.sort_by(|a, b| a.total_cmp(b));
                    shard.release();
                    let _ = std::fs::remove_file(&sp);
                    println!(
                        "  N={count:>5} d={dims:>3} {dtype:?}: size={:>6.2}MB ({:>4}B/vec) write={w_ms:>6.1}ms mmap={o_ms:>5.3}ms search_p50={:>6.3}ms p95={:>6.3}ms",
                        sz as f64 / (1024.0 * 1024.0),
                        dtype.bytes_per_vector(dims),
                        q_ms[5],
                        q_ms[9]
                    );
                }
            }
        }

        // 5. Hybrid RRF fusion
        let fts_r: Vec<(i64, f32)> = (0..500).map(|i| (i, 10.0 - i as f32 * 0.01)).collect();
        let vec_r: Vec<(i64, f32)> = (200..700).map(|i| (i, 0.9 - (i - 200) as f32 * 0.001)).collect();
        let tr = Instant::now();
        for _ in 0..1000 {
            black_box(reciprocal_rank_fusion(&fts_r, &vec_r, 60.0, 20));
        }
        println!(
            "\n[5] RRF fusion (500+500 -> top 20): {:.4} ms/call",
            tr.elapsed().as_secs_f64() * 1000.0 / 1000.0
        );

        // 6. 5-point affine warp (112x112)
        println!("\n[6] 5-point similarity affine warp -> 112x112 RGB");
        for &(label, w, h) in &[("480p", 854u32, 480u32), ("1080p", 1920u32, 1080u32), ("4K", 3840u32, 2160u32)] {
            let rgb = vec![127u8; (w * h * 3) as usize];
            let iters = 200;
            let tw = Instant::now();
            for _ in 0..iters {
                black_box(warp_face_112x112(&rgb, w, h, &ARCFACE_REF_5PT));
            }
            let ms = tw.elapsed().as_secs_f64() * 1000.0 / iters as f64;
            println!("  {label:>5} ({w}x{h}): {ms:.4} ms/face ({:.0} faces/s)", 1000.0 / ms);
        }

        // 7. Face clustering + span merge
        println!("\n[7] Face Clustering (512-d, cosine>=0.55) + Span Merge");
        for &n_obs in &[100usize, 1_000usize, 5_000usize] {
            let base_ids: Vec<Vec<f32>> = (0..25).map(|i| synth_vec(512, 50_000 + i)).collect();
            let dummy_face = DetectedFace {
                x1: 0.0,
                y1: 0.0,
                x2: 100.0,
                y2: 100.0,
                score: 0.92,
                landmarks: ARCFACE_REF_5PT,
            };
            let obs: Vec<FaceObservation> = (0..n_obs)
                .map(|i| {
                    let mut emb = base_ids[i % base_ids.len()].clone();
                    let noise = synth_vec(512, i as u64 + 777);
                    for (e, n) in emb.iter_mut().zip(&noise) {
                        *e += n * 0.05;
                    }
                    let norm = emb.iter().map(|v| v * v).sum::<f32>().sqrt();
                    for e in &mut emb {
                        *e /= norm;
                    }
                    FaceObservation {
                        timestamp_ms: (i as i64) * 3000,
                        face: dummy_face.clone(),
                        embedding: emb,
                    }
                })
                .collect();
            let tc = Instant::now();
            let clusters = cluster_faces(&obs, 0.55, 12_000);
            let ms = tc.elapsed().as_secs_f64() * 1000.0;
            let _ = merge_timestamp_spans(vec![1000, 4000, 20000], 12000);
            println!("  N={n_obs:>4} faces -> {} clusters in {ms:.3} ms", clusters.len());
        }

        // 8. Check if scratch benchmark videos exist and run real FFmpeg probe + scene extract + Tier 1 index
        let videos_dir = std::path::Path::new(
            r"C:\Users\rony0\.gemini\antigravity\brain\dcec1314-64a7-4563-b23b-a6b10ae2fb02\scratch\bench_media\videos",
        );
        if videos_dir.is_dir() {
            println!("\n[8] Real FFmpeg probe_media + extract_scene_keyframes + index_file_tier1");
            let mut db = SemanticDb::open(&tmp.path().join("real_vid.db")).unwrap();
            let mut vids: Vec<_> = std::fs::read_dir(videos_dir)
                .unwrap()
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("mp4"))
                .collect();
            vids.sort();
            for v in vids {
                let sz = std::fs::metadata(&v).map(|m| m.len()).unwrap_or(0);
                let tp = Instant::now();
                let info = probe_media(&v).unwrap();
                let d_probe = tp.elapsed().as_secs_f64() * 1000.0;

                let kf_dir = tmp.path().join(format!("kf_{}", v.file_stem().unwrap().to_string_lossy()));
                let tk = Instant::now();
                let kfs = extract_scene_keyframes(&v, &kf_dir, 0.30, 120).unwrap();
                let d_kf = tk.elapsed().as_secs_f64() * 1000.0;

                let ti = Instant::now();
                let _fid = index_file_tier1(&mut db, &v, true).unwrap();
                let d_idx = ti.elapsed().as_secs_f64() * 1000.0;

                let mb = sz as f64 / (1024.0 * 1024.0);
                println!(
                    "  {} ({mb:>6.2}MB, {}x{}, {:.1}s): probe={d_probe:>6.1}ms | keyframes={} in {d_kf:>7.1}ms ({:.1}MB/s) | tier1_idx={d_idx:>6.1}ms",
                    v.file_name().unwrap().to_string_lossy(),
                    info.width,
                    info.height,
                    info.duration_ms as f64 / 1000.0,
                    kfs.len(),
                    mb / (d_kf / 1000.0).max(1e-6)
                );
            }
        }
    }
}
