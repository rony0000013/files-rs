//! Managed `rclone` virtual filesystem adapter (`Hyperdrive` parity).
//!
//! Uses `rclone` CLI subprocesses off-thread to browse, upload, download, delete,
//! and create directories on Google Drive, OneDrive, Dropbox, S3, B2, Box, WebDAV,
//! and 40+ other cloud providers without vendor sync apps.

use crate::storage::remote_vfs::{RemoteEntry, RemoteUri};
use anyhow::{anyhow, Result};
use std::path::Path;
use std::process::Command;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

/// Configured `rclone` remote entry parsed from `rclone listremotes --long`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RcloneRemote {
    pub name: String,
    pub provider: String,
}

fn rclone_cmd() -> Command {
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut cmd = Command::new("rclone");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Returns true if `rclone` is installed and callable on `PATH`.
pub fn is_rclone_available() -> bool {
    rclone_cmd()
        .arg("version")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Parse lines from `rclone listremotes --long` (e.g. `gdrive:    drive`).
pub fn parse_rclone_remotes(output: &str) -> Vec<RcloneRemote> {
    output
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                return None;
            }
            let (name_part, rest) = trimmed.split_once(':')?;
            let name = name_part.trim();
            if name.is_empty() {
                return None;
            }
            let provider = rest.trim();
            Some(RcloneRemote {
                name: name.to_string(),
                provider: if provider.is_empty() {
                    "unknown".to_string()
                } else {
                    provider.to_string()
                },
            })
        })
        .collect()
}

/// List configured remotes via `rclone listremotes --long`.
pub fn list_rclone_remotes() -> Result<Vec<RcloneRemote>> {
    let out = rclone_cmd()
        .args(["listremotes", "--long"])
        .output()
        .map_err(|e| anyhow!("Failed to invoke rclone: {e}"))?;
    if !out.status.success() {
        return Err(anyhow!(
            "rclone listremotes failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(parse_rclone_remotes(&String::from_utf8_lossy(&out.stdout)))
}

/// Convert `rclone://<remote>/<path>` URI to `rclone` remote path syntax `<remote>:<path>`.
pub fn to_rclone_target(uri: &RemoteUri) -> String {
    let clean_path = uri.path.trim_start_matches('/');
    format!("{}:{}", uri.host, clean_path)
}

/// Parse JSON output from `rclone lsjson <remote>:<path>` into `RemoteEntry` items.
pub fn parse_rclone_lsjson(json: &str, base: &RemoteUri) -> Result<Vec<RemoteEntry>> {
    let val: serde_json::Value =
        serde_json::from_str(json).map_err(|e| anyhow!("Invalid rclone lsjson output: {e}"))?;
    let Some(arr) = val.as_array() else {
        return Err(anyhow!("Expected JSON array from rclone lsjson"));
    };
    let mut entries = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(name) = item.get("Name").and_then(|v| v.as_str()) else {
            continue;
        };
        if name.is_empty() || name == "." || name == ".." {
            continue;
        }
        let is_dir = item
            .get("IsDir")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let size = item
            .get("Size")
            .and_then(|v| v.as_i64())
            .map(|s| if s < 0 { 0 } else { s as u64 })
            .unwrap_or(0);
        let entry_uri = base.join(name);
        entries.push(RemoteEntry {
            name: name.to_string(),
            uri: entry_uri.to_uri_string(),
            is_dir,
            size,
        });
    }
    Ok(entries)
}

/// List a remote directory via `rclone lsjson`.
pub fn list_rclone_dir(uri: &RemoteUri) -> Result<Vec<RemoteEntry>> {
    let target = to_rclone_target(uri);
    let out = rclone_cmd()
        .args(["lsjson", &target])
        .output()
        .map_err(|e| anyhow!("Failed to invoke rclone lsjson: {e}"))?;
    if !out.status.success() {
        return Err(anyhow!(
            "rclone lsjson failed for {target}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    parse_rclone_lsjson(&String::from_utf8_lossy(&out.stdout), uri)
}

/// Download a remote file to a local destination via `rclone copyto`.
pub fn download_rclone_file(uri: &RemoteUri, dest: &Path) -> Result<()> {
    let target = to_rclone_target(uri);
    let out = rclone_cmd()
        .arg("copyto")
        .arg(&target)
        .arg(dest)
        .output()
        .map_err(|e| anyhow!("Failed to invoke rclone copyto: {e}"))?;
    if !out.status.success() {
        return Err(anyhow!(
            "rclone download failed for {target}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

/// Upload a local file to a remote URI via `rclone copyto`.
pub fn upload_rclone_file(local_src: &Path, dest_uri: &RemoteUri) -> Result<()> {
    let target = to_rclone_target(dest_uri);
    let out = rclone_cmd()
        .arg("copyto")
        .arg(local_src)
        .arg(&target)
        .output()
        .map_err(|e| anyhow!("Failed to invoke rclone copyto: {e}"))?;
    if !out.status.success() {
        return Err(anyhow!(
            "rclone upload failed for {target}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

/// Delete a remote file (`rclone deletefile`) or directory (`rclone purge`).
pub fn delete_rclone_entry(uri: &RemoteUri, is_dir: bool) -> Result<()> {
    let target = to_rclone_target(uri);
    let verb = if is_dir { "purge" } else { "deletefile" };
    let out = rclone_cmd()
        .args([verb, &target])
        .output()
        .map_err(|e| anyhow!("Failed to invoke rclone {verb}: {e}"))?;
    if !out.status.success() {
        return Err(anyhow!(
            "rclone {verb} failed for {target}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

/// Create a remote directory via `rclone mkdir`.
pub fn create_rclone_dir(uri: &RemoteUri) -> Result<()> {
    let target = to_rclone_target(uri);
    let out = rclone_cmd()
        .args(["mkdir", &target])
        .output()
        .map_err(|e| anyhow!("Failed to invoke rclone mkdir: {e}"))?;
    if !out.status.success() {
        return Err(anyhow!(
            "rclone mkdir failed for {target}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

/// Spawn `rclone authorize <provider>` to kick off an interactive OAuth flow.
pub fn launch_rclone_authorize(provider: &str) -> Result<()> {
    if provider.trim().is_empty() {
        return Err(anyhow!("Provider name cannot be empty"));
    }
    rclone_cmd()
        .args(["authorize", provider.trim()])
        .spawn()
        .map_err(|e| anyhow!("Failed to spawn rclone authorize: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::remote_vfs::RemoteScheme;

    #[test]
    fn test_parse_rclone_remotes() {
        let sample = "gdrive:          drive\nmy-s3:           s3\n\nbadline\n";
        let remotes = parse_rclone_remotes(sample);
        assert_eq!(remotes.len(), 2);
        assert_eq!(remotes[0].name, "gdrive");
        assert_eq!(remotes[0].provider, "drive");
        assert_eq!(remotes[1].name, "my-s3");
        assert_eq!(remotes[1].provider, "s3");
    }

    #[test]
    fn test_parse_rclone_lsjson() {
        let base = RemoteUri {
            scheme: RemoteScheme::Rclone,
            user: None,
            host: "gdrive".to_string(),
            port: None,
            path: "/Docs".to_string(),
        };
        let json = r#"[
            {"Name":"Report.pdf","Size":4096,"IsDir":false},
            {"Name":"Archive","Size":-1,"IsDir":true}
        ]"#;
        let entries = parse_rclone_lsjson(json, &base).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].name, "Report.pdf");
        assert!(!entries[0].is_dir);
        assert_eq!(entries[0].size, 4096);
        assert_eq!(entries[1].name, "Archive");
        assert!(entries[1].is_dir);
        assert_eq!(entries[1].size, 0);
    }
}
