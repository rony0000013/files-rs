//! Optional Components Manager — extensible registry for user-triggered, 1-click
//! local tool downloads (starting with FFmpeg for video scrubbing/previews/conversions,
//! ready for future add-ons such as Pandoc, Whisper, or local embedding models).

use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionalComponent {
    Ffmpeg,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ComponentStatus {
    NotInstalled,
    InstalledSystem(PathBuf),
    InstalledManaged(PathBuf),
    Installing { progress: f32, message: String },
    Error(String),
}

impl ComponentStatus {
    pub fn is_installed(&self) -> bool {
        matches!(self, Self::InstalledSystem(_) | Self::InstalledManaged(_))
    }

    pub fn is_managed(&self) -> bool {
        matches!(self, Self::InstalledManaged(_))
    }

    pub fn badge_label(&self) -> &'static str {
        match self {
            Self::NotInstalled => "Not installed",
            Self::InstalledSystem(_) => "Installed (System PATH)",
            Self::InstalledManaged(_) => "Installed (Managed)",
            Self::Installing { .. } => "Installing…",
            Self::Error(_) => "Install failed",
        }
    }
}

/// Directory where `files-rs` stores user-installed optional components.
pub fn managed_tools_dir(component: OptionalComponent) -> PathBuf {
    let sub = match component {
        OptionalComponent::Ffmpeg => "ffmpeg",
    };
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("files-rs")
        .join("tools")
        .join(sub)
}

#[inline]
fn exe_name(base: &str) -> String {
    if cfg!(windows) {
        format!("{base}.exe")
    } else {
        base.to_string()
    }
}

fn find_in_path(binary_name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(binary_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Resolve `ffmpeg` binary (managed install first, then system `PATH`).
pub fn resolve_ffmpeg_binary() -> Option<PathBuf> {
    let name = exe_name("ffmpeg");
    let managed = managed_tools_dir(OptionalComponent::Ffmpeg).join(&name);
    if managed.is_file() {
        return Some(managed);
    }
    find_in_path(&name)
}

/// Resolve `ffprobe` binary (managed install first, then system `PATH`).
pub fn resolve_ffprobe_binary() -> Option<PathBuf> {
    let name = exe_name("ffprobe");
    let managed = managed_tools_dir(OptionalComponent::Ffmpeg).join(&name);
    if managed.is_file() {
        return Some(managed);
    }
    find_in_path(&name)
}

/// Detect current FFmpeg installation status without blocking or spawning subprocesses.
pub fn detect_ffmpeg_status() -> ComponentStatus {
    let name = exe_name("ffmpeg");
    let managed = managed_tools_dir(OptionalComponent::Ffmpeg).join(&name);
    if managed.is_file() {
        return ComponentStatus::InstalledManaged(managed);
    }
    if let Some(sys) = find_in_path(&name) {
        return ComponentStatus::InstalledSystem(sys);
    }
    ComponentStatus::NotInstalled
}

/// Extract `ffmpeg` and `ffprobe` binaries from a downloaded zip archive into `dest_dir`.
pub fn extract_ffmpeg_zip(zip_path: &Path, dest_dir: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(dest_dir).context("Failed to create managed tools directory")?;
    let file = std::fs::File::open(zip_path).context("Failed to open downloaded FFmpeg archive")?;
    let mut archive = zip::ZipArchive::new(file).context("Invalid FFmpeg zip archive")?;

    let ffmpeg_name = exe_name("ffmpeg");
    let ffprobe_name = exe_name("ffprobe");
    let mut extracted_ffmpeg: Option<PathBuf> = None;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let entry_name = entry
            .enclosed_name()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));
        let Some(fname) = entry_name else {
            continue;
        };
        if fname.eq_ignore_ascii_case(&ffmpeg_name) || fname.eq_ignore_ascii_case(&ffprobe_name) {
            let out_path = dest_dir.join(&fname);
            let mut out_file = std::fs::File::create(&out_path)?;
            std::io::copy(&mut entry, &mut out_file)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&out_path, std::fs::Permissions::from_mode(0o755));
            }
            if fname.eq_ignore_ascii_case(&ffmpeg_name) {
                extracted_ffmpeg = Some(out_path);
            }
        }
    }

    extracted_ffmpeg.context("Downloaded archive did not contain ffmpeg binary")
}

/// Download and install FFmpeg into `managed_tools_dir(OptionalComponent::Ffmpeg)` (blocking).
pub fn install_ffmpeg_blocking(on_progress: impl Fn(f32, &str)) -> Result<PathBuf> {
    let dest_dir = managed_tools_dir(OptionalComponent::Ffmpeg);
    let tmp_dir = dest_dir.join("_tmp");
    std::fs::create_dir_all(&tmp_dir).context("Failed to create temp download directory")?;

    let result = (|| -> Result<PathBuf> {
        #[cfg(windows)]
        {
            let url = "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip";
            let zip_path = tmp_dir.join("ffmpeg.zip");
            on_progress(0.15, "Downloading FFmpeg essentials…");
            let status = std::process::Command::new("powershell")
                .args([
                    "-NoProfile",
                    "-Command",
                    &format!(
                        "$ProgressPreference = 'SilentlyContinue'; Invoke-WebRequest -Uri '{url}' -OutFile '{}'",
                        zip_path.to_string_lossy().replace('\'', "''")
                    ),
                ])
                .status()
                .context("Failed to launch PowerShell download")?;
            if !status.success() || !zip_path.is_file() {
                anyhow::bail!("FFmpeg download failed");
            }
            on_progress(0.75, "Extracting FFmpeg binaries…");
            let bin = extract_ffmpeg_zip(&zip_path, &dest_dir)?;
            on_progress(1.0, "FFmpeg installed");
            Ok(bin)
        }
        #[cfg(not(windows))]
        {
            on_progress(0.1, "Checking system package manager…");
            anyhow::bail!(
                "On macOS/Linux, please install ffmpeg via your package manager (e.g. `brew install ffmpeg` or `apt install ffmpeg`)."
            );
        }
    })();

    let _ = std::fs::remove_dir_all(&tmp_dir);
    result
}

/// Remove the managed FFmpeg installation directory.
pub fn uninstall_ffmpeg() -> Result<()> {
    let dir = managed_tools_dir(OptionalComponent::Ffmpeg);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).context("Failed to remove managed FFmpeg directory")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_managed_tools_dir_contains_ffmpeg_segment() {
        let dir = managed_tools_dir(OptionalComponent::Ffmpeg);
        assert!(dir.ends_with("ffmpeg"));
        assert!(dir.to_string_lossy().contains("files-rs"));
    }

    #[test]
    fn test_component_status_helpers() {
        assert!(!ComponentStatus::NotInstalled.is_installed());
        assert!(!ComponentStatus::NotInstalled.is_managed());
        assert_eq!(ComponentStatus::NotInstalled.badge_label(), "Not installed");

        let sys = ComponentStatus::InstalledSystem(PathBuf::from("ffmpeg"));
        assert!(sys.is_installed());
        assert!(!sys.is_managed());

        let mgr = ComponentStatus::InstalledManaged(PathBuf::from("ffmpeg"));
        assert!(mgr.is_installed());
        assert!(mgr.is_managed());
    }
}
