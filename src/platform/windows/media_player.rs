//! Native video playback for the preview pane.
//!
//! Default backend is Windows Media Foundation (`IMFSourceReader` pump):
//! hardware-accelerated decode, zero bundling, OS codecs. The decode thread
//! pushes RGBA frames (latest-only, no queue bloat) and PCM-f32 audio into a
//! rodio sink; the GPUI canvas pulls the current frame through an
//! `ImageSource::Custom` closure so no per-frame files or texture leaks occur.
//!
//! `VideoBackend::Ffmpeg` is the reserved cross-platform hook: select it with
//! `FILES_RS_VIDEO_BACKEND=ffmpeg`. It currently falls back to Media
//! Foundation with a notice — the ffmpeg-sidecar frame pump plugs into the
//! same `VideoFrame`/audio-queue contract when it lands.

use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    mpsc, Arc, Mutex,
};

/// Which engine drives in-preview video playback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoBackend {
    /// Windows Media Foundation (default): OS decoders, no extra binaries.
    MediaFoundation,
    /// Reserved for the ffmpeg-sidecar cross-platform pump (falls back to MF).
    Ffmpeg,
}

impl VideoBackend {
    pub fn selected() -> Self {
        match std::env::var("FILES_RS_VIDEO_BACKEND")
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str()
        {
            "ffmpeg" => Self::Ffmpeg,
            _ => Self::MediaFoundation,
        }
    }
}

/// One decoded video frame (RGBA, top-down).
#[derive(Debug, Clone)]
pub struct VideoFrame {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub pts_secs: f64,
}

enum Cmd {
    Play,
    Pause,
    Seek(f64),
    Stop,
}

struct Shared {
    playing: AtomicBool,
    progress_ms: AtomicU64,
    duration_ms: AtomicU64,
    frame: Mutex<Option<Arc<VideoFrame>>>,
    ended: AtomicBool,
    /// Bumped on seek/restart: the audio source drops stale queued PCM.
    /// Boxed in an `Arc` so the audio thread shares the exact counter.
    audio_epoch: Arc<AtomicU64>,
}

/// Handle to a running Media Foundation playback session.
/// Dropping stops the decode thread (via `Cmd::Stop` + join in `Drop`).
pub struct MfPlayer {
    shared: Arc<Shared>,
    cmd: mpsc::Sender<Cmd>,
    audio_mute_tx: mpsc::Sender<bool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl MfPlayer {
    /// Open `path` and prime the first frame. Thread starts paused.
    pub fn open(path: PathBuf, duration_hint_secs: Option<f64>) -> Result<Self, String> {
        let shared = Arc::new(Shared {
            playing: AtomicBool::new(false),
            progress_ms: AtomicU64::new(0),
            duration_ms: AtomicU64::new(
                (duration_hint_secs.unwrap_or(0.0).max(0.0) * 1000.0) as u64,
            ),
            frame: Mutex::new(None),
            ended: AtomicBool::new(false),
            audio_epoch: Arc::new(AtomicU64::new(0)),
        });
        let (cmd_tx, cmd_rx) = mpsc::channel::<Cmd>();
        let (mute_tx, mute_rx) = mpsc::channel::<bool>();
        let s = shared.clone();
        let thread = std::thread::Builder::new()
            .name("mf-video-pump".to_string())
            .spawn(move || Self::pump(path, s, cmd_rx, mute_rx))
            .map_err(|e| format!("spawn decode thread: {}", e))?;
        Ok(Self {
            shared,
            cmd: cmd_tx,
            audio_mute_tx: mute_tx,
            thread: Some(thread),
        })
    }

    pub fn play(&self) {
        let _ = self.cmd.send(Cmd::Play);
    }

    pub fn pause(&self) {
        let _ = self.cmd.send(Cmd::Pause);
    }

    pub fn seek(&self, frac: f32) {
        let dur = (self.duration_secs() * 1000.0) as u64;
        let target = (dur as f64 * frac.clamp(0.0, 1.0) as f64).max(0.0);
        let _ = self.cmd.send(Cmd::Seek(target / 1000.0));
    }

    pub fn set_muted(&self, muted: bool) {
        let _ = self.audio_mute_tx.send(muted);
    }

    pub fn is_playing(&self) -> bool {
        self.shared.playing.load(Ordering::SeqCst)
    }

    pub fn has_ended(&self) -> bool {
        self.shared.ended.load(Ordering::SeqCst)
    }

    pub fn progress_secs(&self) -> f64 {
        self.shared.progress_ms.load(Ordering::SeqCst) as f64 / 1000.0
    }

    pub fn duration_secs(&self) -> f64 {
        self.shared.duration_ms.load(Ordering::SeqCst) as f64 / 1000.0
    }

    /// Latest decoded frame (UI thread converts to `RenderImage` on demand).
    pub fn current_frame(&self) -> Option<Arc<VideoFrame>> {
        self.shared.frame.lock().ok()?.clone()
    }

    fn pump(
        path: PathBuf,
        shared: Arc<Shared>,
        cmd_rx: mpsc::Receiver<Cmd>,
        mute_rx: mpsc::Receiver<bool>,
    ) {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        let prefer_ffmpeg = matches!(
            ext.as_str(),
            "mkv" | "webm" | "flv" | "vob" | "ogv" | "m2ts"
        ) || matches!(VideoBackend::selected(), VideoBackend::Ffmpeg);

        let has_ffmpeg = crate::core::optional_components::resolve_ffmpeg_binary().is_some();

        if prefer_ffmpeg && has_ffmpeg {
            if let Err(e) = Self::pump_ffmpeg(&path, &shared, &cmd_rx, &mute_rx) {
                tracing::warn!("FFmpeg video pump failed for {}: {}", path.display(), e);
            }
            shared.playing.store(false, Ordering::SeqCst);
            return;
        }

        // Check if MF can open and configure streams first so we can fall back to FFmpeg
        // without consuming `cmd_rx` / `mute_rx`!
        let mf_result = Self::pump_inner(&path, &shared, &cmd_rx, &mute_rx);
        if let Err(e) = mf_result {
            tracing::warn!("MF video pump failed for {}: {}", path.display(), e);
            if has_ffmpeg {
                tracing::info!("Falling back to FFmpeg video pump for {}", path.display());
                if let Err(fe) = Self::pump_ffmpeg(&path, &shared, &cmd_rx, &mute_rx) {
                    tracing::warn!("FFmpeg fallback failed for {}: {}", path.display(), fe);
                }
            }
        }
        shared.playing.store(false, Ordering::SeqCst);
    }

    fn probe_video_ffmpeg(path: &std::path::Path) -> (u32, u32, f64) {
        let mut w = 640u32;
        let mut h = 360u32;
        let mut dur = 0.0f64;
        let Some(ffprobe) = crate::core::optional_components::resolve_ffprobe_binary() else {
            return (w, h, dur);
        };
        let mut cmd = std::process::Command::new(ffprobe);
        cmd.args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
        ])
        .arg(path)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        if let Ok(out) = cmd.output()
            && out.status.success()
        {
            let txt = String::from_utf8_lossy(&out.stdout);
            let lines: Vec<&str> = txt.lines().map(|l| l.trim()).filter(|l| !l.is_empty()).collect();
            if lines.len() >= 2 {
                if let Ok(pw) = lines[0].parse::<u32>() {
                    w = pw.max(16);
                }
                if let Ok(ph) = lines[1].parse::<u32>() {
                    h = ph.max(16);
                }
            }
            if let Some(dline) = lines.get(2)
                && let Ok(d) = dline.parse::<f64>()
                && d.is_finite()
                && d > 0.0
            {
                dur = d;
            }
        }
        // Downscale to <= 960px wide (even dimensions) for smooth 24fps CPU playback & low RAM
        if w > 960 {
            let scale = 960.0 / w as f64;
            w = 960;
            h = ((h as f64 * scale).round() as u32).max(16);
        }
        if h > 540 {
            let scale = 540.0 / h as f64;
            h = 540;
            w = ((w as f64 * scale).round() as u32).max(16);
        }
        w = (w & !1).max(16);
        h = (h & !1).max(16);
        (w, h, dur)
    }

    fn decode_single_frame_ffmpeg(
        ffmpeg: &std::path::Path,
        path: &std::path::Path,
        pos_secs: f64,
        w: u32,
        h: u32,
    ) -> Option<Arc<VideoFrame>> {
        let mut cmd = std::process::Command::new(ffmpeg);
        cmd.args(["-v", "error", "-ss", &format!("{:.3}", pos_secs.max(0.0)), "-i"])
            .arg(path)
            .args([
                "-frames:v",
                "1",
                "-vf",
                &format!("scale={w}:{h}"),
                "-pix_fmt",
                "rgba",
                "-f",
                "rawvideo",
                "pipe:1",
            ])
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let out = cmd.output().ok()?;
        let expected = (w as usize) * (h as usize) * 4;
        if out.stdout.len() >= expected {
            Some(Arc::new(VideoFrame {
                rgba: out.stdout[..expected].to_vec(),
                width: w,
                height: h,
                pts_secs: pos_secs,
            }))
        } else {
            None
        }
    }

    fn pump_ffmpeg(
        path: &std::path::Path,
        shared: &Arc<Shared>,
        cmd_rx: &mpsc::Receiver<Cmd>,
        mute_rx: &mpsc::Receiver<bool>,
    ) -> Result<(), String> {
        use std::io::Read;
        use std::process::{Child, Command, Stdio};
        use std::time::{Duration, Instant};

        let ffmpeg = crate::core::optional_components::resolve_ffmpeg_binary()
            .ok_or_else(|| "ffmpeg not installed".to_string())?;
        let (w, h, dur_secs) = Self::probe_video_ffmpeg(path);
        if dur_secs > 0.0 {
            shared
                .duration_ms
                .store((dur_secs * 1000.0) as u64, Ordering::SeqCst);
        }

        // Prime initial frame at t = 0
        if let Some(f) = Self::decode_single_frame_ffmpeg(&ffmpeg, path, 0.0, w, h)
            && let Ok(mut slot) = shared.frame.lock()
        {
            *slot = Some(f);
        }

        let mut playing = false;
        let mut muted = false;
        let mut cur_pos = 0.0f64;
        const FPS: f64 = 24.0;
        let frame_bytes = (w as usize) * (h as usize) * 4;

        let mut v_child: Option<Child> = None;
        let mut v_rx: Option<mpsc::Receiver<Vec<u8>>> = None;
        let mut a_child: Option<Child> = None;
        let mut play_start_instant = Instant::now();
        let mut play_start_pos = 0.0f64;
        let mut frame_index: u64 = 0;

        let (audio_tx, audio_rx) = mpsc::channel::<Vec<f32>>();
        let audio_tx_opt = Some(audio_tx);
        let _audio_sink = rodio::DeviceSinkBuilder::open_default_sink().ok();
        let audio_player = _audio_sink
            .as_ref()
            .map(|s| rodio::Player::connect_new(s.mixer()));
        if let Some(ref p) = audio_player {
            let src = MfAudioSource::new(audio_rx, 2, 44100, shared.audio_epoch.clone());
            p.append(src);
        }

        let stop_children =
            |vc: &mut Option<Child>, vrx: &mut Option<mpsc::Receiver<Vec<u8>>>, ac: &mut Option<Child>| {
                if let Some(mut c) = vc.take() {
                    let _ = c.kill();
                    let _ = c.wait();
                }
                *vrx = None;
                if let Some(mut c) = ac.take() {
                    let _ = c.kill();
                    let _ = c.wait();
                }
                shared.audio_epoch.fetch_add(1, Ordering::SeqCst);
            };

        let start_children = |pos: f64,
                              atx_src: &Option<mpsc::Sender<Vec<f32>>>|
         -> (Option<Child>, Option<mpsc::Receiver<Vec<u8>>>, Option<Child>) {
            let mut vcmd = Command::new(&ffmpeg);
            vcmd.args(["-v", "error", "-ss", &format!("{:.3}", pos.max(0.0)), "-i"])
                .arg(path)
                .args([
                    "-vf",
                    &format!("scale={w}:{h},fps={FPS}"),
                    "-pix_fmt",
                    "rgba",
                    "-f",
                    "rawvideo",
                    "pipe:1",
                ])
                .stdout(Stdio::piped())
                .stderr(Stdio::null());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                vcmd.creation_flags(0x0800_0000);
            }
            let mut vc = vcmd.spawn().ok();
            let vrx = vc.as_mut().and_then(|c| c.stdout.take()).map(|mut stdout| {
                let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(3);
                std::thread::Builder::new()
                    .name("ffmpeg-v-reader".to_string())
                    .spawn(move || {
                        loop {
                            let mut buf = vec![0u8; frame_bytes];
                            if stdout.read_exact(&mut buf).is_err() {
                                break;
                            }
                            if tx.send(buf).is_err() {
                                break;
                            }
                        }
                    })
                    .ok();
                rx
            });

            let mut acmd = Command::new(&ffmpeg);
            acmd.args(["-v", "error", "-ss", &format!("{:.3}", pos.max(0.0)), "-i"])
                .arg(path)
                .args(["-vn", "-f", "f32le", "-ac", "2", "-ar", "44100", "pipe:1"])
                .stdout(Stdio::piped())
                .stderr(Stdio::null());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                acmd.creation_flags(0x0800_0000);
            }
            let mut ac = acmd.spawn().ok();
            if let (Some(c), Some(atx)) = (ac.as_mut(), atx_src.clone())
                && let Some(mut aout) = c.stdout.take()
            {
                let epoch_snap = shared.audio_epoch.load(Ordering::SeqCst);
                let epoch_arc = shared.audio_epoch.clone();
                std::thread::Builder::new()
                    .name("ffmpeg-a-reader".to_string())
                    .spawn(move || {
                        let mut raw = vec![0u8; 4096 * 4];
                        loop {
                            if epoch_arc.load(Ordering::SeqCst) != epoch_snap {
                                break;
                            }
                            match aout.read(&mut raw) {
                                Ok(0) | Err(_) => break,
                                Ok(n) => {
                                    let samples_n = n / 4;
                                    let mut samples = Vec::with_capacity(samples_n);
                                    for &chunk in raw[..samples_n * 4].as_chunks::<4>().0 {
                                        samples.push(f32::from_le_bytes(chunk));
                                    }
                                    if atx.send(samples).is_err() {
                                        break;
                                    }
                                }
                            }
                        }
                    })
                    .ok();
            }

            (vc, vrx, ac)
        };

        loop {
            while let Ok(m) = mute_rx.try_recv() {
                muted = m;
                if let Some(ref p) = audio_player {
                    p.set_volume(if muted { 0.0 } else { 1.0 });
                }
            }

            let cmd_opt = if playing {
                cmd_rx.try_recv().ok()
            } else {
                match cmd_rx.recv_timeout(Duration::from_millis(50)) {
                    Ok(c) => Some(c),
                    Err(mpsc::RecvTimeoutError::Timeout) => None,
                    Err(mpsc::RecvTimeoutError::Disconnected) => Some(Cmd::Stop),
                }
            };

            if let Some(cmd) = cmd_opt {
                match cmd {
                    Cmd::Play => {
                        if !playing {
                            if shared.ended.swap(false, Ordering::SeqCst) {
                                cur_pos = 0.0;
                            }
                            stop_children(&mut v_child, &mut v_rx, &mut a_child);
                            let (vc, vrx, ac) = start_children(cur_pos, &audio_tx_opt);
                            v_child = vc;
                            v_rx = vrx;
                            a_child = ac;
                            playing = true;
                            shared.playing.store(true, Ordering::SeqCst);
                            play_start_instant = Instant::now();
                            play_start_pos = cur_pos;
                            frame_index = 0;
                            if let Some(ref p) = audio_player {
                                p.set_volume(if muted { 0.0 } else { 1.0 });
                                p.play();
                            }
                        }
                    }
                    Cmd::Pause => {
                        if playing {
                            playing = false;
                            shared.playing.store(false, Ordering::SeqCst);
                            stop_children(&mut v_child, &mut v_rx, &mut a_child);
                            if let Some(ref p) = audio_player {
                                p.pause();
                            }
                        }
                    }
                    Cmd::Seek(target) => {
                        cur_pos = target.max(0.0);
                        shared
                            .progress_ms
                            .store((cur_pos * 1000.0) as u64, Ordering::SeqCst);
                        shared.ended.store(false, Ordering::SeqCst);
                        stop_children(&mut v_child, &mut v_rx, &mut a_child);
                        if playing {
                            let (vc, vrx, ac) = start_children(cur_pos, &audio_tx_opt);
                            v_child = vc;
                            v_rx = vrx;
                            a_child = ac;
                            play_start_instant = Instant::now();
                            play_start_pos = cur_pos;
                            frame_index = 0;
                        } else if let Some(f) =
                            Self::decode_single_frame_ffmpeg(&ffmpeg, path, cur_pos, w, h)
                            && let Ok(mut slot) = shared.frame.lock()
                        {
                            *slot = Some(f);
                        }
                    }
                    Cmd::Stop => {
                        stop_children(&mut v_child, &mut v_rx, &mut a_child);
                        drop(audio_tx_opt);
                        break;
                    }
                }
            }

            if playing {
                if let Some(ref rx) = v_rx {
                    let target_elapsed = Duration::from_secs_f64(frame_index as f64 / FPS);
                    let elapsed = play_start_instant.elapsed();
                    if elapsed < target_elapsed {
                        std::thread::sleep((target_elapsed - elapsed).min(Duration::from_millis(12)));
                        continue;
                    }
                    match rx.recv_timeout(Duration::from_millis(80)) {
                        Ok(rgba) => {
                            frame_index += 1;
                            cur_pos = play_start_pos + (frame_index as f64 / FPS);
                            shared
                                .progress_ms
                                .store((cur_pos * 1000.0) as u64, Ordering::SeqCst);
                            if let Ok(mut slot) = shared.frame.lock() {
                                *slot = Some(Arc::new(VideoFrame {
                                    rgba,
                                    width: w,
                                    height: h,
                                    pts_secs: cur_pos,
                                }));
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => {
                            playing = false;
                            shared.playing.store(false, Ordering::SeqCst);
                            shared.ended.store(true, Ordering::SeqCst);
                            stop_children(&mut v_child, &mut v_rx, &mut a_child);
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                    }
                } else {
                    playing = false;
                    shared.playing.store(false, Ordering::SeqCst);
                }
            }
        }

        stop_children(&mut v_child, &mut v_rx, &mut a_child);
        Ok(())
    }

    #[cfg(windows)]
    fn pump_inner(
        path: &std::path::Path,
        shared: &Arc<Shared>,
        cmd_rx: &mpsc::Receiver<Cmd>,
        mute_rx: &mpsc::Receiver<bool>,
    ) -> Result<(), String> {
        use windows::core::HSTRING;
        use windows::Win32::Media::MediaFoundation::*;
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
        
        use windows::Win32::System::Variant::VT_UI8;

        struct ComMfGuard {
            com_ok: bool,
            mf_ok: bool,
        }
        impl Drop for ComMfGuard {
            fn drop(&mut self) {
                unsafe {
                    if self.mf_ok {
                        let _ = MFShutdown();
                    }
                    if self.com_ok {
                        windows::Win32::System::Com::CoUninitialize();
                    }
                }
            }
        }

        unsafe {
            let com_hr = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_FULL).map_err(|e| {
                if com_hr.is_ok() {
                    windows::Win32::System::Com::CoUninitialize();
                }
                format!("MFStartup: {:?}", e)
            })?;
            let _com_mf_guard = ComMfGuard {
                com_ok: com_hr.is_ok(),
                mf_ok: true,
            };

            let reader: IMFSourceReader = MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), None)
                .map_err(|e| format!("open: {:?}", e))?;

            // Duration (100ns units) for the scrub bar.
            if let Ok(prop) = reader.GetPresentationAttribute(
                MF_SOURCE_READER_MEDIASOURCE.0 as u32,
                &MF_PD_DURATION as *const _,
            )
                && prop.Anonymous.Anonymous.vt == VT_UI8 {
                    let hns = prop.Anonymous.Anonymous.Anonymous.uhVal;
                    if hns > 0 {
                        shared.duration_ms.store(hns / 10_000, Ordering::SeqCst);
                    }
                }

            // Video: first video stream -> RGB32.
            reader
                .SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)
                .map_err(|e| format!("deselect: {:?}", e))?;
            let vstream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
            reader.SetStreamSelection(vstream, true).map_err(|e| format!("vstream: {:?}", e))?;
            let vtype = MFCreateMediaType().map_err(|e| format!("mediatype: {:?}", e))?;
            vtype.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(|e| format!("v maj: {:?}", e))?;
            vtype.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32).map_err(|e| format!("v sub: {:?}", e))?;
            reader
                .SetCurrentMediaType(vstream, None, &vtype)
                .map_err(|e| format!("v type: {:?}", e))?;

            // Native frame size for buffer math.
            let native = reader.GetCurrentMediaType(vstream).map_err(|e| format!("v cur: {:?}", e))?;
            let mut vw: u32 = 640;
            let mut vh: u32 = 360;
            if let Ok(packed) = native.GetUINT64(&MF_MT_FRAME_SIZE) {
                vw = ((packed >> 32) as u32).max(16);
                vh = ((packed & 0xFFFF_FFFF) as u32).max(16);
            }
            let mut stride: i32 = (vw * 4) as i32;
            if let Ok(s) = native.GetUINT32(&MF_MT_DEFAULT_STRIDE) {
                stride = s as i32;
            }

            // Audio: first audio stream -> PCM f32 stereo 44.1k (may be absent).
            let astream = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
            let has_audio = reader.SetStreamSelection(astream, true).is_ok();
            let mut audio_rate = 44100u32;
            if has_audio
                && let Ok(atype) = MFCreateMediaType() {
                    let _ = atype.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio);
                    let _ = atype.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float);
                    let _ = atype.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2);
                    let _ = atype.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 44100);
                    if reader.SetCurrentMediaType(astream, None, &atype).is_ok()
                        && let Ok(cur) = reader.GetCurrentMediaType(astream)
                            && let Ok(r) = cur.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND) {
                                audio_rate = r.max(8000);
                            }
                }

            // rodio output (created once; silence when no audio stream).
            let mut device = rodio::DeviceSinkBuilder::open_default_sink()
                .map_err(|e| format!("audio out: {}", e))?;
            device.log_on_drop(false);
            let player = std::sync::Arc::new(rodio::Player::connect_new(device.mixer()));
            player.pause();
            let (pcm_tx, pcm_rx) = mpsc::sync_channel::<Vec<f32>>(64);
            let rodio_player = player.clone();
            let audio_epoch = shared.audio_epoch.clone();
            std::thread::Builder::new()
                .name("mf-audio-feed".to_string())
                .spawn(move || {
                    rodio_player.append(MfAudioSource::new(pcm_rx, 2, audio_rate, audio_epoch));
                })
                .map_err(|e| format!("audio thread: {}", e))?;

            let mut muted = false;
            let mut base_pts = 0.0f64; // sample-time at last (re)start
            let mut base_instant = std::time::Instant::now();
            let mut playing = false;
            let mut need_seek: Option<f64> = None;

            // Prime first frame so the canvas never starts blank.
            let prime = Self::read_video_frame(&reader, vstream, vw, vh, stride);
            if let Ok((rgba, pts)) = prime {
                *shared.frame.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(VideoFrame { rgba, width: vw, height: vh, pts_secs: pts }));
                shared.progress_ms.store((pts * 1000.0) as u64, Ordering::SeqCst);
            }

            loop {
                // Commands (non-blocking drain).
                let mut stop = false;
                while let Ok(cmd) = cmd_rx.try_recv() {
                    match cmd {
                        Cmd::Play => {
                            if shared.ended.swap(false, Ordering::SeqCst) {
                                // Restart from 0 after natural end.
                                let _ = reader.Flush(vstream);
                                if has_audio {
                                    let _ = reader.Flush(astream);
                                }
                                Self::seek_to(&reader, vstream, astream, has_audio, 0.0);
                                shared.progress_ms.store(0, Ordering::SeqCst);
                                shared.audio_epoch.fetch_add(1, Ordering::SeqCst);
                            }
                            base_instant = std::time::Instant::now();
                            base_pts = shared.progress_ms.load(Ordering::SeqCst) as f64 / 1000.0;
                            playing = true;
                            shared.playing.store(true, Ordering::SeqCst);
                            player.play();
                        }
                        Cmd::Pause => {
                            playing = false;
                            shared.playing.store(false, Ordering::SeqCst);
                            player.pause();
                        }
                        Cmd::Seek(t) => {
                            need_seek = Some(t.max(0.0));
                        }
                        Cmd::Stop => {
                            stop = true;
                            break;
                        }
                    }
                }
                if stop {
                    break;
                }
                while let Ok(m) = mute_rx.try_recv() {
                    muted = m;
                }
                player.set_volume(if muted { 0.0 } else { 1.0 });

                if let Some(t) = need_seek.take() {
                    let _ = reader.Flush(vstream);
                    if has_audio {
                        let _ = reader.Flush(astream);
                    }
                    Self::seek_to(&reader, vstream, astream, has_audio, t);
                    base_pts = t;
                    base_instant = std::time::Instant::now();
                    shared.audio_epoch.fetch_add(1, Ordering::SeqCst);
                    shared.progress_ms.store((t * 1000.0) as u64, Ordering::SeqCst);
                    // Show the seek landing frame immediately.
                    if let Ok((rgba, pts)) = Self::read_video_frame(&reader, vstream, vw, vh, stride) {
                        *shared.frame.lock().unwrap_or_else(|e| e.into_inner()) =
                            Some(Arc::new(VideoFrame { rgba, width: vw, height: vh, pts_secs: pts }));
                        shared.progress_ms.store((pts * 1000.0) as u64, Ordering::SeqCst);
                    }
                    if !playing {
                        // Stay paused on the seek frame.
                        std::thread::sleep(std::time::Duration::from_millis(30));
                        continue;
                    }
                }

                if !playing {
                    std::thread::sleep(std::time::Duration::from_millis(30));
                    continue;
                }

                // Pace: playhead in stream time.
                let playhead = base_pts + base_instant.elapsed().as_secs_f64();
                match Self::read_video_frame(&reader, vstream, vw, vh, stride) {
                    Ok((rgba, pts)) => {
                        if pts < playhead - 0.25 {
                            continue; // late after seek: drop
                        }
                        if pts > playhead + 0.06 {
                            let wait = ((pts - playhead) as f32).min(0.5);
                            std::thread::sleep(std::time::Duration::from_secs_f32(wait));
                        }
                        *shared.frame.lock().unwrap_or_else(|e| e.into_inner()) =
                            Some(Arc::new(VideoFrame { rgba, width: vw, height: vh, pts_secs: pts }));
                        shared.progress_ms.store((pts * 1000.0) as u64, Ordering::SeqCst);
                        // Keep audio roughly in sync: drain decoded PCM while behind video.
                        if has_audio {
                            for _ in 0..4 {
                                match Self::read_audio_chunk(&reader, astream) {
                                    Ok(pcm) if !pcm.is_empty() => {
                                        if pcm_tx.try_send(pcm).is_err() {
                                            break; // sink buffer full: backpressure
                                        }
                                    }
                                    _ => break,
                                }
                            }
                        }
                    }
                    Err(e) if e == "eos" => {
                        playing = false;
                        shared.playing.store(false, Ordering::SeqCst);
                        shared.ended.store(true, Ordering::SeqCst);
                        player.pause();
                    }
                    Err(_) => {
                        std::thread::sleep(std::time::Duration::from_millis(15));
                    }
                }
            }
            Ok(())
        }
    }

    #[cfg(windows)]
    fn seek_to(
        reader: &windows::Win32::Media::MediaFoundation::IMFSourceReader,
        vstream: u32,
        astream: u32,
        has_audio: bool,
        secs: f64,
    ) {
        use windows::Win32::System::Com::StructuredStorage::{
            PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
        };
        use windows::core::GUID;
        use windows::Win32::System::Variant::VT_I8;
        unsafe {
            let hns = (secs.max(0.0) * 10_000_000.0) as i64;
            let var = PROPVARIANT {
                Anonymous: PROPVARIANT_0 {
                    Anonymous: std::mem::ManuallyDrop::new(PROPVARIANT_0_0 {
                        vt: VT_I8,
                        wReserved1: 0,
                        wReserved2: 0,
                        wReserved3: 0,
                        Anonymous: PROPVARIANT_0_0_0 { hVal: hns },
                    }),
                },
            };
            let _ = reader.SetCurrentPosition(&GUID::zeroed(), &var);
            let _ = vstream;
            let _ = astream;
            let _ = has_audio;
        }
    }

    /// Read one video sample -> (top-down RGBA, pts secs). Err("eos") at end.
    #[cfg(windows)]
    fn read_video_frame(
        reader: &windows::Win32::Media::MediaFoundation::IMFSourceReader,
        vstream: u32,
        w: u32,
        h: u32,
        stride: i32,
    ) -> Result<(Vec<u8>, f64), String> {
        use windows::Win32::Media::MediaFoundation::*;
        unsafe {
            let mut flags = 0u32;
            let mut ts = 0i64;
            let mut sample: Option<IMFSample> = None;
            reader
                .ReadSample(vstream, 0, None, Some(&mut flags), Some(&mut ts), Some(&mut sample))
                .map_err(|e| format!("read: {:?}", e))?;
            if (flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                return Err("eos".to_string());
            }
            let Some(sample) = sample else {
                return Err("skip".to_string());
            };
            let buf = sample
                .ConvertToContiguousBuffer()
                .map_err(|e| format!("contig: {:?}", e))?;
            let mut ptr: *mut u8 = std::ptr::null_mut();
            let mut max_len = 0u32;
            buf.Lock(&mut ptr, None, Some(&mut max_len)).map_err(|e| format!("lock: {:?}", e))?;
            let row_bytes = (w as usize) * 4;
            let abs_stride = (stride.unsigned_abs() as usize).max(row_bytes);
            let need_src = abs_stride * (h as usize);
            let need_dst = row_bytes * (h as usize);
            if ptr.is_null() || (max_len as usize) < need_src {
                let _ = buf.Unlock();
                return Err("short buffer".to_string());
            }
            let src = std::slice::from_raw_parts(ptr, max_len as usize);
            // RGB32 == BGRX (possibly bottom-up when stride < 0). Force alpha = 255 for RGBA.
            let mut rgba = vec![0u8; need_dst];
            let bottom_up = stride < 0;
            for y in 0..(h as usize) {
                let sy = if bottom_up { h as usize - 1 - y } else { y };
                let srow = &src[sy * abs_stride..sy * abs_stride + row_bytes];
                let drow = &mut rgba[y * row_bytes..(y + 1) * row_bytes];
                for (d, s) in drow.as_chunks_mut::<4>().0.iter_mut().zip(srow.as_chunks::<4>().0) {
                    d[0] = s[2];
                    d[1] = s[1];
                    d[2] = s[0];
                    d[3] = 255;
                }
            }
            let _ = buf.Unlock();
            Ok((rgba, ts as f64 / 10_000_000.0))
        }
    }

    /// Read one audio sample -> interleaved f32 PCM (or empty when none ready).
    #[cfg(windows)]
    fn read_audio_chunk(
        reader: &windows::Win32::Media::MediaFoundation::IMFSourceReader,
        astream: u32,
    ) -> Result<Vec<f32>, String> {
        use windows::Win32::Media::MediaFoundation::*;
        unsafe {
            let mut flags = 0u32;
            let mut sample: Option<IMFSample> = None;
            reader
                .ReadSample(astream, 0, None, Some(&mut flags), None, Some(&mut sample))
                .map_err(|e| format!("aread: {:?}", e))?;
            let sample = match sample {
                Some(s) => s,
                None => return Ok(Vec::new()),
            };
            let buf = sample
                .ConvertToContiguousBuffer()
                .map_err(|e| format!("acontig: {:?}", e))?;
            let mut ptr: *mut u8 = std::ptr::null_mut();
            let mut cur_len = 0u32;
            buf.Lock(&mut ptr, None, Some(&mut cur_len)).map_err(|e| format!("alock: {:?}", e))?;
            let samples = if ptr.is_null() || cur_len < 4 {
                Vec::new()
            } else {
                let raw = std::slice::from_raw_parts(ptr, cur_len as usize);
                raw.as_chunks::<4>().0.iter()
                    .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                    .collect()
            };
            let _ = buf.Unlock();
            Ok(samples)
        }
    }

    #[cfg(not(windows))]
    fn pump_inner(
        path: &std::path::Path,
        shared: &Arc<Shared>,
        cmd_rx: &mpsc::Receiver<Cmd>,
        _mute_rx: &mpsc::Receiver<bool>,
    ) -> Result<(), String> {
        use std::io::Read;
        use std::process::{Command, Stdio};

        let probe_out = Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=width,height:format=duration",
                "-of",
                "csv=p=0",
            ])
            .arg(path)
            .output();
        let (src_w, src_h, dur_secs) = match probe_out {
            Ok(out) if out.status.success() => {
                let text = String::from_utf8_lossy(&out.stdout);
                let mut w = 640u32;
                let mut h = 360u32;
                let mut d = 0.0f64;
                for line in text.lines() {
                    let parts: Vec<&str> = line.trim().split(',').collect();
                    if parts.len() == 2 {
                        w = parts[0].parse().unwrap_or(640);
                        h = parts[1].parse().unwrap_or(360);
                    } else if parts.len() == 1 {
                        d = parts[0].parse().unwrap_or(0.0);
                    }
                }
                (w, h, d)
            }
            _ => {
                for cmd in cmd_rx {
                    if matches!(cmd, Cmd::Stop) {
                        break;
                    }
                }
                return Ok(());
            }
        };

        if dur_secs > 0.0 {
            shared
                .duration_ms
                .store((dur_secs * 1000.0) as u64, Ordering::Relaxed);
        }
        let target_w = 640u32.min(src_w.max(2)) & !1;
        let target_h = (((src_h as f64 / src_w.max(1) as f64) * target_w as f64).round() as u32)
            .max(2)
            & !1;
        let frame_bytes = (target_w as usize) * (target_h as usize) * 4;
        let fps = 24.0f64;
        let frame_interval = std::time::Duration::from_secs_f64(1.0 / fps);

        let spawn_ffmpeg = |seek_secs: f64| -> Option<std::process::Child> {
            let mut cmd = Command::new("ffmpeg");
            cmd.args(["-loglevel", "quiet"]);
            if seek_secs > 0.0 {
                cmd.args(["-ss", &format!("{seek_secs:.3}")]);
            }
            cmd.arg("-i")
                .arg(path)
                .args([
                    "-vf",
                    &format!("scale={target_w}:{target_h},fps={fps}"),
                    "-f",
                    "rawvideo",
                    "-pix_fmt",
                    "rgba",
                    "-",
                ])
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .ok()
        };

        let mut seek_base = 0.0f64;
        let mut frame_idx = 0u64;
        let mut child = spawn_ffmpeg(0.0);
        let mut buf = vec![0u8; frame_bytes];

        loop {
            while let Ok(cmd) = cmd_rx.try_recv() {
                match cmd {
                    Cmd::Play => shared.playing.store(true, Ordering::Relaxed),
                    Cmd::Pause => shared.playing.store(false, Ordering::Relaxed),
                    Cmd::Seek(secs) => {
                        if let Some(mut c) = child.take() {
                            let _ = c.kill();
                            let _ = c.wait();
                        }
                        seek_base = secs.max(0.0);
                        frame_idx = 0;
                        shared
                            .progress_ms
                            .store((seek_base * 1000.0) as u64, Ordering::Relaxed);
                        shared.ended.store(false, Ordering::Relaxed);
                        child = spawn_ffmpeg(seek_base);
                    }
                    Cmd::Stop => {
                        if let Some(mut c) = child.take() {
                            let _ = c.kill();
                            let _ = c.wait();
                        }
                        return Ok(());
                    }
                }
            }

            if !shared.playing.load(Ordering::Relaxed) {
                std::thread::sleep(std::time::Duration::from_millis(16));
                continue;
            }

            let Some(ref mut c) = child else {
                shared.ended.store(true, Ordering::Relaxed);
                std::thread::sleep(std::time::Duration::from_millis(20));
                continue;
            };
            let Some(ref mut stdout) = c.stdout else {
                let _ = c.kill();
                child = None;
                continue;
            };
            if stdout.read_exact(&mut buf).is_ok() {
                let pts = seek_base + (frame_idx as f64 / fps);
                frame_idx += 1;
                shared
                    .progress_ms
                    .store((pts * 1000.0) as u64, Ordering::Relaxed);
                if let Ok(mut slot) = shared.frame.lock() {
                    *slot = Some(Arc::new(VideoFrame {
                        rgba: buf.clone(),
                        width: target_w,
                        height: target_h,
                        pts_secs: pts,
                    }));
                }
                std::thread::sleep(frame_interval);
            } else {
                let _ = c.wait();
                child = None;
                shared.playing.store(false, Ordering::Relaxed);
                shared.ended.store(true, Ordering::Relaxed);
            }
        }
    }
}

impl Drop for MfPlayer {
    fn drop(&mut self) {
        let _ = self.cmd.send(Cmd::Stop);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// rodio source pulling decoded PCM from the MF pump.
struct MfAudioSource {
    rx: mpsc::Receiver<Vec<f32>>,
    buf: std::collections::VecDeque<f32>,
    channels: u16,
    rate: u32,
    epoch: Arc<AtomicU64>,
    seen_epoch: u64,
}

impl MfAudioSource {
    fn new(
        rx: mpsc::Receiver<Vec<f32>>,
        channels: u16,
        rate: u32,
        epoch: Arc<AtomicU64>,
    ) -> Self {
        let seen_epoch = epoch.load(Ordering::SeqCst);
        Self { rx, buf: std::collections::VecDeque::new(), channels, rate, epoch, seen_epoch }
    }
}

impl Iterator for MfAudioSource {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        let cur_epoch = self.epoch.load(Ordering::SeqCst);
        if cur_epoch != self.seen_epoch {
            self.seen_epoch = cur_epoch;
            self.buf.clear();
            while self.rx.try_recv().is_ok() {}
        }
        let mut disconnected = false;
        while self.buf.len() < 1024 {
            match self.rx.try_recv() {
                Ok(chunk) => self.buf.extend(chunk),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    disconnected = true;
                    break;
                }
            }
        }
        if let Some(sample) = self.buf.pop_front() {
            Some(sample)
        } else if disconnected {
            None
        } else {
            Some(0.0)
        }
    }
}

impl rodio::Source for MfAudioSource {
    fn channels(&self) -> std::num::NonZero<u16> {
        std::num::NonZero::new(self.channels).unwrap_or(std::num::NonZero::new(2).unwrap())
    }
    fn sample_rate(&self) -> std::num::NonZero<u32> {
        std::num::NonZero::new(self.rate).unwrap_or(std::num::NonZero::new(44100).unwrap())
    }
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn total_duration(&self) -> Option<std::time::Duration> {
        None
    }
}
