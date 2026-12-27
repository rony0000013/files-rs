//! Optional Components Manager — extensible registry for user-triggered, 1-click
//! local tool downloads (starting with FFmpeg for video scrubbing/previews/conversions,
//! ready for future add-ons such as Pandoc, Whisper, or local embedding models).

use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionalComponent {
    Ffmpeg,
    Pdfium,
    LlamaServer,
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
        OptionalComponent::Pdfium => "pdfium",
        OptionalComponent::LlamaServer => "llama-cpp",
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

/// Resolve `llama-server` binary for GGUF sidecar embeddings (managed install first, then `PATH`).
pub fn resolve_llama_server_binary() -> Option<PathBuf> {
    let name = exe_name("llama-server");
    let managed = managed_tools_dir(OptionalComponent::LlamaServer).join(&name);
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
            use std::os::windows::process::CommandExt;
            let status = std::process::Command::new("powershell")
                .args([
                    "-NoProfile",
                    "-Command",
                    &format!(
                        "$ProgressPreference = 'SilentlyContinue'; Invoke-WebRequest -Uri '{url}' -OutFile '{}'",
                        zip_path.to_string_lossy().replace('\'', "''")
                    ),
                ])
                .creation_flags(0x0800_0000)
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

#[inline]
fn pdfium_lib_name() -> &'static str {
    if cfg!(windows) {
        "pdfium.dll"
    } else if cfg!(target_os = "macos") {
        "libpdfium.dylib"
    } else {
        "libpdfium.so"
    }
}

/// Resolve the optional PDFium dynamic library (managed tools dir first, then executable dir).
pub fn resolve_pdfium_library() -> Option<PathBuf> {
    let lib_name = pdfium_lib_name();
    let managed = managed_tools_dir(OptionalComponent::Pdfium).join(lib_name);
    if managed.is_file() {
        return Some(managed);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let beside = dir.join(lib_name);
        if beside.is_file() {
            return Some(beside);
        }
    }
    None
}

/// Detect current PDFium installation status without blocking.
pub fn detect_pdfium_status() -> ComponentStatus {
    let lib_name = pdfium_lib_name();
    let managed = managed_tools_dir(OptionalComponent::Pdfium).join(lib_name);
    if managed.is_file() {
        return ComponentStatus::InstalledManaged(managed);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let beside = dir.join(lib_name);
        if beside.is_file() {
            return ComponentStatus::InstalledSystem(beside);
        }
    }
    ComponentStatus::NotInstalled
}

/// Minimal pure-Rust POSIX ustar `.tgz` extractor targeting a single filename (e.g. `pdfium.dll`).
pub fn extract_file_from_tgz(tgz_path: &Path, target_basename: &str, out_path: &Path) -> Result<PathBuf> {
    use std::io::Read;
    let file = std::fs::File::open(tgz_path).context("Failed to open downloaded .tgz archive")?;
    let mut gz = flate2::read::GzDecoder::new(file);
    let mut header = [0u8; 512];

    while gz.read_exact(&mut header).is_ok() {
        if header.iter().all(|&b| b == 0) {
            break;
        }
        let name_end = header[..100].iter().position(|&b| b == 0).unwrap_or(100);
        let name = String::from_utf8_lossy(&header[..name_end]);
        let size_end = header[124..136].iter().position(|&b| b == 0 || b == b' ').unwrap_or(12);
        let size_str = std::str::from_utf8(&header[124..124 + size_end]).unwrap_or("0").trim();
        let file_size = u64::from_str_radix(size_str, 8).unwrap_or(0);
        let padded_size = file_size.div_ceil(512) * 512;

        let base = Path::new(name.as_ref())
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        if base.eq_ignore_ascii_case(target_basename) && file_size > 0 {
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut out = std::fs::File::create(out_path)?;
            let mut limited = (&mut gz).take(file_size);
            std::io::copy(&mut limited, &mut out)?;
            return Ok(out_path.to_path_buf());
        } else if padded_size > 0 {
            let mut skip = (&mut gz).take(padded_size);
            let _ = std::io::copy(&mut skip, &mut std::io::sink());
        }
    }

    anyhow::bail!("Archive did not contain {target_basename}")
}

/// Download and install PDFium into `managed_tools_dir(OptionalComponent::Pdfium)` (blocking).
pub fn install_pdfium_blocking(on_progress: impl Fn(f32, &str)) -> Result<PathBuf> {
    let dest_dir = managed_tools_dir(OptionalComponent::Pdfium);
    let tmp_dir = dest_dir.join("_tmp");
    std::fs::create_dir_all(&tmp_dir).context("Failed to create temp download directory")?;

    let result = (|| -> Result<PathBuf> {
        #[cfg(windows)]
        {
            let url = "https://github.com/bblanchon/pdfium-binaries/releases/latest/download/pdfium-win-x64.tgz";
            let tgz_path = tmp_dir.join("pdfium.tgz");
            on_progress(0.15, "Downloading PDFium binary…");
            use std::os::windows::process::CommandExt;
            let status = std::process::Command::new("powershell")
                .args([
                    "-NoProfile",
                    "-Command",
                    &format!(
                        "$ProgressPreference = 'SilentlyContinue'; Invoke-WebRequest -Uri '{url}' -OutFile '{}'",
                        tgz_path.to_string_lossy().replace('\'', "''")
                    ),
                ])
                .creation_flags(0x0800_0000)
                .status()
                .context("Failed to launch PowerShell download")?;
            if !status.success() || !tgz_path.is_file() {
                anyhow::bail!("PDFium download failed");
            }
            on_progress(0.75, "Extracting pdfium.dll…");
            let out_path = dest_dir.join(pdfium_lib_name());
            let bin = extract_file_from_tgz(&tgz_path, pdfium_lib_name(), &out_path)?;
            on_progress(1.0, "PDFium installed");
            Ok(bin)
        }
        #[cfg(not(windows))]
        {
            on_progress(0.1, "Checking platform support…");
            anyhow::bail!(
                "On macOS/Linux, place {} inside `{}` (or use the built-in pure-Rust pdf-render engine).",
                pdfium_lib_name(),
                dest_dir.display()
            );
        }
    })();

    let _ = std::fs::remove_dir_all(&tmp_dir);
    result
}

/// Remove the managed PDFium installation directory.
pub fn uninstall_pdfium() -> Result<()> {
    let dir = managed_tools_dir(OptionalComponent::Pdfium);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).context("Failed to remove managed PDFium directory")?;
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

    #[test]
    fn test_managed_tools_dir_contains_pdfium_segment() {
        let dir = managed_tools_dir(OptionalComponent::Pdfium);
        assert!(dir.ends_with("pdfium"));
        assert!(dir.to_string_lossy().contains("files-rs"));
    }

    #[test]
    fn test_detect_pdfium_status_returns_valid_variant() {
        let status = detect_pdfium_status();
        assert!(!status.badge_label().is_empty());
    }
}
