//! Persistent `portable-pty` terminal session backed by [`files_core::vt_screen::VtScreen`].

use files_core::vt_screen::VtScreen;
use parking_lot::Mutex;
use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// A live persistent shell session powering the embedded `F4` terminal drawer.
pub struct PtyTerminalSession {
    writer: Box<dyn Write + Send>,
    _master: Box<dyn MasterPty + Send>,
    _child: Box<dyn Child + Send + Sync>,
    screen: Arc<Mutex<VtScreen>>,
    version: Arc<AtomicU64>,
}

impl PtyTerminalSession {
    /// Spawn a persistent shell inside `initial_dir` with a rolling VT100 screen buffer.
    pub fn spawn(initial_dir: &Path) -> Result<Self, String> {
        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows: 24,
                cols: 120,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| format!("Failed to open PTY: {e}"))?;

        #[cfg(windows)]
        let mut cmd = {
            let mut c = CommandBuilder::new("powershell.exe");
            c.arg("-NoLogo");
            c
        };
        #[cfg(not(windows))]
        let mut cmd = {
            let shell = std::env::var("SHELL").unwrap_or_else(|_| "sh".to_string());
            CommandBuilder::new(shell)
        };
        if initial_dir.is_dir() {
            cmd.cwd(initial_dir);
        }

        let child = pair
            .slave
            .spawn_command(cmd)
            .map_err(|e| format!("Failed to spawn shell in PTY: {e}"))?;
        let mut reader = pair
            .master
            .try_clone_reader()
            .map_err(|e| format!("Failed to clone PTY reader: {e}"))?;
        let writer = pair
            .master
            .take_writer()
            .map_err(|e| format!("Failed to open PTY writer: {e}"))?;

        let screen = Arc::new(Mutex::new(VtScreen::new(500)));
        let screen_bg = screen.clone();
        let version = Arc::new(AtomicU64::new(0));
        let version_bg = version.clone();
        std::thread::Builder::new()
            .name("files-rs-pty-reader".to_string())
            .spawn(move || {
                let mut buf = [0u8; 4096];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            screen_bg.lock().feed(&buf[..n]);
                            version_bg.fetch_add(1, Ordering::Release);
                        }
                    }
                }
            })
            .map_err(|e| format!("Failed to start PTY reader thread: {e}"))?;

        Ok(Self {
            writer,
            _master: pair.master,
            _child: child,
            screen,
            version,
        })
    }

    /// Write a command line followed by Enter into the persistent shell.
    pub fn write_line(&mut self, line: &str) -> Result<(), String> {
        let mut payload = line.as_bytes().to_vec();
        payload.push(b'\r');
        #[cfg(not(windows))]
        payload.push(b'\n');
        self.writer
            .write_all(&payload)
            .map_err(|e| format!("PTY write failed: {e}"))?;
        self.writer
            .flush()
            .map_err(|e| format!("PTY flush failed: {e}"))
    }

    /// Change the persistent shell's working directory to `dir`.
    pub fn cd_to(&mut self, dir: &Path) -> Result<(), String> {
        if !dir.is_dir() {
            return Ok(());
        }
        #[cfg_attr(not(windows), allow(unused_variables))]
        let escaped = dir.to_string_lossy().replace('\'', "''");
        #[cfg(windows)]
        let cmd = format!("Set-Location -LiteralPath '{escaped}'");
        #[cfg(not(windows))]
        let cmd = format!("cd '{}'", dir.to_string_lossy().replace('\'', "'\\''"));
        self.write_line(&cmd)
    }

    /// Snapshot the most recent `max_lines` from the rolling VT100 buffer.
    pub fn snapshot_lines(&self, max_lines: usize) -> Vec<String> {
        let guard = self.screen.lock();
        let all = guard.lines();
        let start = all.len().saturating_sub(max_lines);
        all[start..].to_vec()
    }

    /// Clear the rolling VT100 buffer.
    pub fn clear_screen(&self) {
        self.screen.lock().clear();
        self.version.fetch_add(1, Ordering::Release);
    }

    /// Monotonic counter incremented whenever the PTY reader appends output.
    pub fn version(&self) -> u64 {
        self.version.load(Ordering::Acquire)
    }
}
