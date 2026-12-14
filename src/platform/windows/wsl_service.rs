//! WSL distro detection via Windows registry.
//! Enumerates installed WSL distros and provides their \\wsl$\ paths.

#[cfg(windows)]
use winreg::enums::*;
#[cfg(windows)]
use winreg::RegKey;

use crate::core::path_util::FilesPath;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WslDistroInfo {
    pub name: String,
    pub display_name: String,
    pub version: u32,
    pub base_path: String,
    pub unc_path: String,
    #[serde(default)]
    pub is_running: bool,
}

impl WslDistroInfo {
    pub fn new(name: String, display_name: String, version: u32) -> Self {
        let base_path = format!("\\\\wsl$\\{}", name);
        Self {
            name,
            display_name,
            version,
            base_path: base_path.clone(),
            unc_path: base_path,
            is_running: false,
        }
    }
    pub fn root(&self) -> FilesPath {
        FilesPath::new(self.unc_path.as_str())
    }
}

/// Parse stdout from `wsl.exe --list --running --quiet` (handles both UTF-8 and UTF-16LE).
pub fn parse_wsl_list_output(bytes: &[u8]) -> std::collections::HashSet<String> {
    let text = if bytes.contains(&0u8) {
        let start = if bytes.starts_with(&[0xFF, 0xFE]) { 2 } else { 0 };
        let u16s: Vec<u16> = bytes[start..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        String::from_utf16_lossy(&u16s)
    } else {
        String::from_utf8_lossy(bytes)
            .trim_start_matches('\u{FEFF}')
            .to_string()
    };

    text.lines()
        .map(|l| l.trim().trim_matches('\0').to_ascii_lowercase())
        .filter(|l| !l.is_empty())
        .collect()
}

#[cfg(windows)]
pub fn query_running_wsl_distros() -> std::collections::HashSet<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let Ok(out) = std::process::Command::new("wsl.exe")
        .args(["--list", "--running", "--quiet"])
        .env("WSL_UTF8", "1")
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    else {
        return std::collections::HashSet::new();
    };
    if !out.status.success() {
        return std::collections::HashSet::new();
    }
    parse_wsl_list_output(&out.stdout)
}

#[cfg(not(windows))]
pub fn query_running_wsl_distros() -> std::collections::HashSet<String> {
    std::collections::HashSet::new()
}

#[cfg(windows)]
pub fn start_wsl_distro(name: &str) -> anyhow::Result<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let out = std::process::Command::new("wsl.exe")
        .args(["-d", name, "--", "/bin/true"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()?;
    if out.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        anyhow::bail!(
            "Failed to start WSL distro '{}': {}",
            name,
            if stderr.is_empty() {
                format!("exit code {:?}", out.status.code())
            } else {
                stderr
            }
        )
    }
}

#[cfg(not(windows))]
pub fn start_wsl_distro(_name: &str) -> anyhow::Result<()> {
    anyhow::bail!("WSL is only supported on Windows")
}

#[cfg(windows)]
pub fn stop_wsl_distro(name: &str) -> anyhow::Result<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let out = std::process::Command::new("wsl.exe")
        .args(["--terminate", name])
        .creation_flags(CREATE_NO_WINDOW)
        .output()?;
    if out.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        anyhow::bail!(
            "Failed to stop WSL distro '{}': {}",
            name,
            if stderr.is_empty() {
                format!("exit code {:?}", out.status.code())
            } else {
                stderr
            }
        )
    }
}

#[cfg(not(windows))]
pub fn stop_wsl_distro(_name: &str) -> anyhow::Result<()> {
    anyhow::bail!("WSL is only supported on Windows")
}

#[cfg(windows)]
pub fn enumerate_wsl_distros_with_running() -> (Vec<WslDistroInfo>, std::collections::HashSet<String>) {
    let running = query_running_wsl_distros();
    let mut distros = Vec::new();
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    // WSL distros are listed as GUID subkeys under HKCU\Software\Microsoft\Windows\CurrentVersion\Lxss
    if let Ok(lxss_key) = hkcu.open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Lxss") {
        for subkey_name in lxss_key.enum_keys().filter_map(|r| r.ok()) {
            if let Ok(distros_key) = lxss_key.open_subkey(&subkey_name) {
                let name: String = distros_key
                    .get_value("DistributionName")
                    .ok()
                    .unwrap_or_default();
                let version: u32 = distros_key.get_value::<u32, _>("Version").unwrap_or(0);
                let reg_base_path: String =
                    distros_key.get_value("BasePath").ok().unwrap_or_default();
                if !name.is_empty() {
                    let display = name.clone();
                    let mut dist = WslDistroInfo::new(name.clone(), display, version);
                    dist.is_running = running.contains(&name.to_ascii_lowercase());
                    if !reg_base_path.is_empty() {
                        dist.base_path = reg_base_path;
                    }
                    distros.push(dist);
                }
            }
        }
    }
    (distros, running)
}

#[cfg(not(windows))]
pub fn enumerate_wsl_distros_with_running() -> (Vec<WslDistroInfo>, std::collections::HashSet<String>) {
    (Vec::new(), std::collections::HashSet::new())
}

#[cfg(windows)]
pub fn enumerate_wsl_distros() -> Vec<WslDistroInfo> {
    enumerate_wsl_distros_with_running().0
}

#[cfg(not(windows))]
pub fn enumerate_wsl_distros() -> Vec<WslDistroInfo> {
    Vec::new()
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn test_wsl_distro_unc_path() {
        let info = WslDistroInfo::new("Ubuntu".to_string(), "Ubuntu".to_string(), 2);
        assert_eq!(info.unc_path, "\\\\wsl$\\Ubuntu");
        assert_eq!(info.root().as_path().to_string_lossy(), "\\\\wsl$\\Ubuntu");
        assert!(!info.is_running);
    }

    #[test]
    fn test_parse_wsl_list_output_utf8_and_utf16le() {
        let utf8 = b"Ubuntu-22.04\r\nDebian\r\n";
        let set8 = parse_wsl_list_output(utf8);
        assert!(set8.contains("ubuntu-22.04"));
        assert!(set8.contains("debian"));

        let mut utf16 = vec![0xFFu8, 0xFEu8];
        for ch in "Kali\r\nUbuntu\r\n".encode_utf16() {
            utf16.extend_from_slice(&ch.to_le_bytes());
        }
        let set16 = parse_wsl_list_output(&utf16);
        assert!(set16.contains("kali"));
        assert!(set16.contains("ubuntu"));
    }
}
