//! Cross-platform Remote VFS (`FTP` / `FTPS` / `SFTP` / `WebDAV` / `WebDAVS` / `S3`).
//!
//! Uses zero extra heavy TLS/SSH dependencies by delegating network transport to the OS's
//! standard CLI clients (`curl`, `sftp`, `aws`) off-thread with `CREATE_NO_WINDOW` on Windows,
//! paired with pure, unit-tested URI & directory-listing parsers (`quick-xml` for WebDAV PROPFIND).

use anyhow::{bail, Context, Result};
use quick_xml::events::Event;
use quick_xml::Reader;
use std::path::Path;
use std::process::Command;

/// Supported remote virtual filesystem schemes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RemoteScheme {
    Ftp,
    Ftps,
    Sftp,
    WebDav,
    WebDavs,
    S3,
    Rclone,
}

impl RemoteScheme {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ftp => "ftp",
            Self::Ftps => "ftps",
            Self::Sftp => "sftp",
            Self::WebDav => "webdav",
            Self::WebDavs => "webdavs",
            Self::S3 => "s3",
            Self::Rclone => "rclone",
        }
    }

    pub fn as_curl_scheme(self) -> &'static str {
        match self {
            Self::WebDav => "http",
            Self::WebDavs => "https",
            other => other.as_str(),
        }
    }
}

/// Parsed remote VFS URI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteUri {
    pub scheme: RemoteScheme,
    pub user: Option<String>,
    pub host: String,
    pub port: Option<u16>,
    pub path: String,
}

/// Normalized entry returned from a remote directory listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteEntry {
    pub name: String,
    pub uri: String,
    pub is_dir: bool,
    pub size: u64,
}

/// Returns `true` if `raw` begins with a supported remote VFS scheme.
pub fn is_remote_uri(raw: &str) -> bool {
    let lower = raw.trim().to_ascii_lowercase();
    [
        "ftp://",
        "ftps://",
        "sftp://",
        "webdav://",
        "dav://",
        "webdavs://",
        "davs://",
        "s3://",
        "rclone://",
    ]
    .iter()
    .any(|prefix| lower.starts_with(prefix))
}

/// Parse a remote URI string into [`RemoteUri`].
pub fn parse_remote_uri(raw: &str) -> Result<RemoteUri> {
    let s = raw.trim();
    let (scheme_str, rest) = s
        .split_once("://")
        .with_context(|| format!("missing scheme separator in remote URI: {s}"))?;
    let scheme = match scheme_str.to_ascii_lowercase().as_str() {
        "ftp" => RemoteScheme::Ftp,
        "ftps" => RemoteScheme::Ftps,
        "sftp" => RemoteScheme::Sftp,
        "webdav" | "dav" => RemoteScheme::WebDav,
        "webdavs" | "davs" => RemoteScheme::WebDavs,
        "s3" => RemoteScheme::S3,
        "rclone" => RemoteScheme::Rclone,
        other => bail!("unsupported remote scheme: {other}"),
    };

    let (authority, path_part) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if authority.is_empty() {
        bail!("missing host in remote URI: {s}");
    }
    let (user, host_port) = match authority.rsplit_once('@') {
        Some((u, hp)) => (Some(u.to_string()), hp),
        None => (None, authority),
    };
    let (host, port) = if host_port.starts_with('[') {
        if let Some(end) = host_port.find(']') {
            let h = &host_port[..=end];
            let p = host_port[end + 1..]
                .strip_prefix(':')
                .and_then(|s| s.parse::<u16>().ok());
            (h.to_string(), p)
        } else {
            (host_port.to_string(), None)
        }
    } else if let Some((h, p_str)) = host_port.rsplit_once(':') {
        let p = p_str.parse::<u16>().ok();
        if p.is_some() {
            (h.to_string(), p)
        } else {
            (host_port.to_string(), None)
        }
    } else {
        (host_port.to_string(), None)
    };

    if host.is_empty() {
        bail!("missing host in remote URI: {s}");
    }
    let path = if path_part.is_empty() {
        "/".to_string()
    } else {
        path_part.to_string()
    };

    Ok(RemoteUri {
        scheme,
        user,
        host,
        port,
        path,
    })
}

impl RemoteUri {
    /// Format back into a canonical URI string using the declared scheme.
    pub fn to_uri_string(&self) -> String {
        self.format_with_scheme(self.scheme.as_str())
    }

    /// Format using transport scheme (`http`/`https` for WebDAV/WebDAVS).
    pub fn to_transport_url(&self) -> String {
        self.format_with_scheme(self.scheme.as_curl_scheme())
    }

    fn format_with_scheme(&self, scheme: &str) -> String {
        let auth = match &self.user {
            Some(u) => format!("{u}@"),
            None => String::new(),
        };
        let port = match self.port {
            Some(p) => format!(":{p}"),
            None => String::new(),
        };
        let path = if self.path.starts_with('/') {
            self.path.clone()
        } else {
            format!("/{}", self.path)
        };
        format!("{scheme}://{auth}{}{port}{path}", self.host)
    }

    /// Join a single child segment onto this remote URI.
    pub fn join(&self, child: &str) -> RemoteUri {
        let trimmed_base = self.path.trim_end_matches('/');
        let trimmed_child = child.trim_start_matches('/');
        let next_path = if trimmed_base.is_empty() {
            format!("/{trimmed_child}")
        } else {
            format!("{trimmed_base}/{trimmed_child}")
        };
        RemoteUri {
            scheme: self.scheme,
            user: self.user.clone(),
            host: self.host.clone(),
            port: self.port,
            path: next_path,
        }
    }

    /// Return the parent directory URI, or `None` if already at root `/`.
    pub fn parent(&self) -> Option<RemoteUri> {
        let trimmed = self.path.trim_end_matches('/');
        if trimmed.is_empty() {
            return None;
        }
        let parent_path = match trimmed.rfind('/') {
            Some(0) | None => "/".to_string(),
            Some(idx) => trimmed[..idx].to_string(),
        };
        Some(RemoteUri {
            scheme: self.scheme,
            user: self.user.clone(),
            host: self.host.clone(),
            port: self.port,
            path: parent_path,
        })
    }
}

/// Parse WebDAV `PROPFIND` XML responses into [`RemoteEntry`] items.
pub fn parse_webdav_propfind_xml(xml: &str, base: &RemoteUri) -> Vec<RemoteEntry> {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut out = Vec::new();
    let mut in_response = false;
    let mut cur_tag = String::new();
    let mut href = String::new();
    let mut size: u64 = 0;
    let mut is_dir = false;
    let base_trimmed = base.path.trim_end_matches('/');

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let local = local_xml_name(e.name().as_ref());
                if local == "response" {
                    in_response = true;
                    href.clear();
                    size = 0;
                    is_dir = false;
                } else if in_response {
                    if local == "collection" {
                        is_dir = true;
                    }
                    cur_tag = local;
                }
            }
            Ok(Event::Empty(e)) => {
                if in_response && local_xml_name(e.name().as_ref()) == "collection" {
                    is_dir = true;
                }
            }
            Ok(Event::Text(e)) => {
                if in_response {
                    let t = e.as_ref();
                    let val = t.trim();
                    match cur_tag.as_str() {
                        "href" => href.push_str(val),
                        "getcontentlength" => {
                            if let Ok(n) = val.parse::<u64>() {
                                size = n;
                            }
                        }
                        _ => {}
                    }
                }
            }
            Ok(Event::End(e)) => {
                let local = local_xml_name(e.name().as_ref());
                if local == "response" && in_response {
                    in_response = false;
                    let norm_href = href.trim().trim_end_matches('/');
                    let is_self = norm_href == base_trimmed
                        || (norm_href.is_empty() && base_trimmed.is_empty());
                    if !is_self
                        && let Some(name) = norm_href
                            .rsplit('/')
                            .next()
                            .filter(|n| !n.is_empty())
                    {
                        let child_uri = base.join(name);
                        out.push(RemoteEntry {
                            name: name.to_string(),
                            uri: child_uri.to_uri_string(),
                            is_dir,
                            size: if is_dir { 0 } else { size },
                        });
                    }
                }
                cur_tag.clear();
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    out
}

fn local_xml_name(raw: &str) -> String {
    raw.rsplit(':').next().unwrap_or(raw).to_ascii_lowercase()
}

/// Parse Unix `ls -l` output lines (used by FTP / FTPS / SFTP).
pub fn parse_unix_ls_lines(output: &str, base: &RemoteUri) -> Vec<RemoteEntry> {
    let mut out = Vec::new();
    for line in output.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("total ") {
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 9 {
            continue;
        }
        let perms = parts[0];
        let is_dir = perms.starts_with('d');
        let size = if is_dir {
            0
        } else {
            parts[4].parse::<u64>().unwrap_or(0)
        };
        let name = parts[8..].join(" ");
        if name == "." || name == ".." {
            continue;
        }
        out.push(RemoteEntry {
            uri: base.join(&name).to_uri_string(),
            name,
            is_dir,
            size,
        });
    }
    out
}

/// Parse `aws s3 ls` output lines into [`RemoteEntry`] items.
pub fn parse_s3_ls_lines(output: &str, base: &RemoteUri) -> Vec<RemoteEntry> {
    let mut out = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(prefix) = trimmed.strip_prefix("PRE ") {
            let name = prefix.trim().trim_end_matches('/');
            if !name.is_empty() {
                out.push(RemoteEntry {
                    uri: base.join(name).to_uri_string(),
                    name: name.to_string(),
                    is_dir: true,
                    size: 0,
                });
            }
            continue;
        }
        let parts: Vec<&str> = trimmed.split_whitespace().collect();
        if parts.len() >= 4 {
            let size = parts[2].parse::<u64>().unwrap_or(0);
            let name = parts[3..].join(" ");
            if !name.is_empty() {
                out.push(RemoteEntry {
                    uri: base.join(&name).to_uri_string(),
                    name,
                    is_dir: false,
                    size,
                });
            }
        }
    }
    out
}

fn hidden_command(program: &str) -> Command {
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

/// List a remote directory off-thread using the OS CLI transport (`curl`, `sftp`, `aws`).
pub fn list_remote_dir(uri: &RemoteUri) -> Result<Vec<RemoteEntry>> {
    match uri.scheme {
        RemoteScheme::WebDav | RemoteScheme::WebDavs => {
            let url = uri.to_transport_url();
            let out = hidden_command("curl")
                .args(["-sS", "--fail", "-X", "PROPFIND", "-H", "Depth: 1", &url])
                .output()
                .context("failed to run curl for WebDAV PROPFIND")?;
            if !out.status.success() {
                bail!(
                    "WebDAV PROPFIND failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                );
            }
            let xml = String::from_utf8_lossy(&out.stdout);
            Ok(parse_webdav_propfind_xml(&xml, uri))
        }
        RemoteScheme::Ftp | RemoteScheme::Ftps => {
            let url = if uri.path.ends_with('/') {
                uri.to_transport_url()
            } else {
                format!("{}/", uri.to_transport_url())
            };
            let out = hidden_command("curl")
                .args(["-sS", "--fail", &url])
                .output()
                .context("failed to run curl for FTP/FTPS listing")?;
            if !out.status.success() {
                bail!(
                    "FTP listing failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                );
            }
            Ok(parse_unix_ls_lines(&String::from_utf8_lossy(&out.stdout), uri))
        }
        RemoteScheme::Sftp => {
            let target = match &uri.user {
                Some(u) => format!("{u}@{}", uri.host),
                None => uri.host.clone(),
            };
            let mut cmd = hidden_command("sftp");
            if let Some(p) = uri.port {
                cmd.args(["-P", &p.to_string()]);
            }
            cmd.args(["-b", "-", &target]);
            let mut child = cmd
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .context("failed to spawn sftp client")?;
            if let Some(mut stdin) = child.stdin.take() {
                use std::io::Write;
                let _ = writeln!(stdin, "ls -l \"{}\"", uri.path);
            }
            let out = child.wait_with_output()?;
            if !out.status.success() {
                bail!(
                    "SFTP listing failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                );
            }
            Ok(parse_unix_ls_lines(&String::from_utf8_lossy(&out.stdout), uri))
        }
        RemoteScheme::S3 => {
            let s3_url = if uri.path.ends_with('/') {
                uri.to_uri_string()
            } else {
                format!("{}/", uri.to_uri_string())
            };
            let out = hidden_command("aws")
                .args(["s3", "ls", &s3_url])
                .output()
                .context("failed to run aws cli for S3 listing")?;
            if !out.status.success() {
                bail!(
                    "S3 listing failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                );
            }
            Ok(parse_s3_ls_lines(&String::from_utf8_lossy(&out.stdout), uri))
        }
        RemoteScheme::Rclone => crate::storage::rclone_service::list_rclone_dir(uri),
    }
}

/// Download a single remote file to `dest`.
pub fn download_remote_file(uri: &RemoteUri, dest: &Path) -> Result<()> {
    match uri.scheme {
        RemoteScheme::WebDav
        | RemoteScheme::WebDavs
        | RemoteScheme::Ftp
        | RemoteScheme::Ftps => {
            let url = uri.to_transport_url();
            let out = hidden_command("curl")
                .args(["-sSL", "--fail", "-o"])
                .arg(dest)
                .arg(&url)
                .output()
                .context("failed to run curl download")?;
            if !out.status.success() {
                bail!(
                    "download failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                );
            }
            Ok(())
        }
        RemoteScheme::Sftp => {
            let target = match &uri.user {
                Some(u) => format!("{u}@{}", uri.host),
                None => uri.host.clone(),
            };
            let mut cmd = hidden_command("sftp");
            if let Some(p) = uri.port {
                cmd.args(["-P", &p.to_string()]);
            }
            cmd.args(["-b", "-", &target]);
            let mut child = cmd
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .context("failed to spawn sftp client")?;
            if let Some(mut stdin) = child.stdin.take() {
                use std::io::Write;
                let _ = writeln!(stdin, "get \"{}\" \"{}\"", uri.path, dest.display());
            }
            let out = child.wait_with_output()?;
            if !out.status.success() {
                bail!(
                    "SFTP download failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                );
            }
            Ok(())
        }
        RemoteScheme::S3 => {
            let url = uri.to_uri_string();
            let out = hidden_command("aws")
                .args(["s3", "cp", &url])
                .arg(dest)
                .output()
                .context("failed to run aws s3 cp")?;
            if !out.status.success() {
                bail!(
                    "S3 download failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                );
            }
            Ok(())
        }
        RemoteScheme::Rclone => crate::storage::rclone_service::download_rclone_file(uri, dest),
    }
}

/// Upload a local file to a remote VFS destination URI (`S3`, `WebDAV/WebDAVS`, `FTP/FTPS`, `SFTP`).
pub fn upload_remote_file(local_src: &Path, dest_uri: &RemoteUri) -> Result<()> {
    match dest_uri.scheme {
        RemoteScheme::WebDav
        | RemoteScheme::WebDavs
        | RemoteScheme::Ftp
        | RemoteScheme::Ftps => {
            let url = dest_uri.to_transport_url();
            let out = hidden_command("curl")
                .args(["-sSL", "--fail", "-T"])
                .arg(local_src)
                .arg(&url)
                .output()
                .context("failed to run curl upload")?;
            if !out.status.success() {
                bail!(
                    "upload failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                );
            }
            Ok(())
        }
        RemoteScheme::Sftp => {
            let target = match &dest_uri.user {
                Some(u) => format!("{u}@{}", dest_uri.host),
                None => dest_uri.host.clone(),
            };
            let mut cmd = hidden_command("sftp");
            if let Some(p) = dest_uri.port {
                cmd.args(["-P", &p.to_string()]);
            }
            cmd.args(["-b", "-", &target]);
            let mut child = cmd
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .context("failed to spawn sftp client")?;
            if let Some(mut stdin) = child.stdin.take() {
                use std::io::Write;
                let _ = writeln!(stdin, "put \"{}\" \"{}\"", local_src.display(), dest_uri.path);
            }
            let out = child.wait_with_output()?;
            if !out.status.success() {
                bail!(
                    "SFTP upload failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                );
            }
            Ok(())
        }
        RemoteScheme::S3 => {
            let url = dest_uri.to_uri_string();
            let out = hidden_command("aws")
                .args(["s3", "cp"])
                .arg(local_src)
                .arg(&url)
                .output()
                .context("failed to run aws s3 cp upload")?;
            if !out.status.success() {
                bail!(
                    "S3 upload failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                );
            }
            Ok(())
        }
        RemoteScheme::Rclone => {
            crate::storage::rclone_service::upload_rclone_file(local_src, dest_uri)
        }
    }
}

/// Delete a remote file or directory (`is_dir`) on `S3`, `WebDAV/WebDAVS`, `FTP/FTPS`, or `SFTP`.
pub fn delete_remote_entry(uri: &RemoteUri, is_dir: bool) -> Result<()> {
    match uri.scheme {
        RemoteScheme::WebDav | RemoteScheme::WebDavs => {
            let url = uri.to_transport_url();
            let out = hidden_command("curl")
                .args(["-sS", "--fail", "-X", "DELETE", &url])
                .output()
                .context("failed to run curl WebDAV DELETE")?;
            if !out.status.success() {
                bail!(
                    "WebDAV delete failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                );
            }
            Ok(())
        }
        RemoteScheme::Ftp | RemoteScheme::Ftps => {
            let url = uri.to_transport_url();
            let quote = if is_dir {
                format!("RMD {}", uri.path)
            } else {
                format!("DELE {}", uri.path)
            };
            let out = hidden_command("curl")
                .args(["-sS", "--fail", "-Q", &quote, &url])
                .output()
                .context("failed to run curl FTP delete")?;
            if !out.status.success() {
                bail!(
                    "FTP delete failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                );
            }
            Ok(())
        }
        RemoteScheme::Sftp => {
            let target = match &uri.user {
                Some(u) => format!("{u}@{}", uri.host),
                None => uri.host.clone(),
            };
            let mut cmd = hidden_command("sftp");
            if let Some(p) = uri.port {
                cmd.args(["-P", &p.to_string()]);
            }
            cmd.args(["-b", "-", &target]);
            let mut child = cmd
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .context("failed to spawn sftp client")?;
            if let Some(mut stdin) = child.stdin.take() {
                use std::io::Write;
                let op = if is_dir { "rmdir" } else { "rm" };
                let _ = writeln!(stdin, "{op} \"{}\"", uri.path);
            }
            let out = child.wait_with_output()?;
            if !out.status.success() {
                bail!(
                    "SFTP delete failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                );
            }
            Ok(())
        }
        RemoteScheme::S3 => {
            let url = uri.to_uri_string();
            let mut cmd = hidden_command("aws");
            cmd.args(["s3", "rm", &url]);
            if is_dir {
                cmd.arg("--recursive");
            }
            let out = cmd.output().context("failed to run aws s3 rm")?;
            if !out.status.success() {
                bail!(
                    "S3 delete failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                );
            }
            Ok(())
        }
        RemoteScheme::Rclone => crate::storage::rclone_service::delete_rclone_entry(uri, is_dir),
    }
}

/// Create a remote directory (`MKCOL` for WebDAV, `mkdir` for SFTP, empty prefix object for S3).
pub fn create_remote_dir(uri: &RemoteUri) -> Result<()> {
    match uri.scheme {
        RemoteScheme::WebDav | RemoteScheme::WebDavs => {
            let url = uri.to_transport_url();
            let out = hidden_command("curl")
                .args(["-sS", "--fail", "-X", "MKCOL", &url])
                .output()
                .context("failed to run curl WebDAV MKCOL")?;
            if !out.status.success() {
                bail!(
                    "WebDAV MKCOL failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                );
            }
            Ok(())
        }
        RemoteScheme::Ftp | RemoteScheme::Ftps => {
            let url = uri.to_transport_url();
            let quote = format!("MKD {}", uri.path);
            let out = hidden_command("curl")
                .args(["-sS", "--fail", "-Q", &quote, &url])
                .output()
                .context("failed to run curl FTP MKD")?;
            if !out.status.success() {
                bail!(
                    "FTP mkdir failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                );
            }
            Ok(())
        }
        RemoteScheme::Sftp => {
            let target = match &uri.user {
                Some(u) => format!("{u}@{}", uri.host),
                None => uri.host.clone(),
            };
            let mut cmd = hidden_command("sftp");
            if let Some(p) = uri.port {
                cmd.args(["-P", &p.to_string()]);
            }
            cmd.args(["-b", "-", &target]);
            let mut child = cmd
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .context("failed to spawn sftp client")?;
            if let Some(mut stdin) = child.stdin.take() {
                use std::io::Write;
                let _ = writeln!(stdin, "mkdir \"{}\"", uri.path);
            }
            let out = child.wait_with_output()?;
            if !out.status.success() {
                bail!(
                    "SFTP mkdir failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                );
            }
            Ok(())
        }
        RemoteScheme::S3 => {
            let key_url = if uri.path.ends_with('/') {
                uri.to_uri_string()
            } else {
                format!("{}/", uri.to_uri_string())
            };
            let mut cmd = hidden_command("aws");
            cmd.args(["s3", "cp", "-", &key_url])
                .stdin(std::process::Stdio::null());
            let out = cmd.output().context("failed to run aws s3 mkdir")?;
            if !out.status.success() {
                bail!(
                    "S3 mkdir failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                );
            }
            Ok(())
        }
        RemoteScheme::Rclone => crate::storage::rclone_service::create_rclone_dir(uri),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_remote_uri_all_schemes() {
        assert!(is_remote_uri("ftp://example.com/pub"));
        assert!(is_remote_uri("SFTP://alice@host.local:2222/home/alice"));
        assert!(is_remote_uri("webdavs://cloud.example.com/dav/docs"));
        assert!(is_remote_uri("s3://my-bucket/prefix/"));
        assert!(!is_remote_uri("C:\\Users\\Alice"));

        let sftp = parse_remote_uri("sftp://alice@host.local:2222/home/alice").unwrap();
        assert_eq!(sftp.scheme, RemoteScheme::Sftp);
        assert_eq!(sftp.user.as_deref(), Some("alice"));
        assert_eq!(sftp.host, "host.local");
        assert_eq!(sftp.port, Some(2222));
        assert_eq!(sftp.path, "/home/alice");

        let dav = parse_remote_uri("webdavs://cloud.example.com/dav").unwrap();
        assert_eq!(dav.to_transport_url(), "https://cloud.example.com/dav");
    }

    #[test]
    fn test_remote_uri_join_and_parent() {
        let base = parse_remote_uri("s3://my-bucket/media/movies").unwrap();
        let child = base.join("dune.mkv");
        assert_eq!(child.to_uri_string(), "s3://my-bucket/media/movies/dune.mkv");
        assert_eq!(
            child.parent().unwrap().to_uri_string(),
            "s3://my-bucket/media/movies"
        );
        let root = parse_remote_uri("s3://my-bucket/").unwrap();
        assert!(root.parent().is_none());
    }

    #[test]
    fn test_parse_webdav_propfind_xml() {
        let base = parse_remote_uri("webdavs://dav.example.com/files/").unwrap();
        let xml = r#"<?xml version="1.0"?>
        <D:multistatus xmlns:D="DAV:">
          <D:response>
            <D:href>/files/</D:href>
            <D:propstat><D:prop><D:resourcetype><D:collection/></D:resourcetype></D:prop></D:propstat>
          </D:response>
          <D:response>
            <D:href>/files/Docs/</D:href>
            <D:propstat><D:prop><D:resourcetype><D:collection/></D:resourcetype></D:prop></D:propstat>
          </D:response>
          <D:response>
            <D:href>/files/report.pdf</D:href>
            <D:propstat><D:prop><D:getcontentlength>4096</D:getcontentlength></D:prop></D:propstat>
          </D:response>
        </D:multistatus>"#;
        let entries = parse_webdav_propfind_xml(xml, &base);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].name, "Docs");
        assert!(entries[0].is_dir);
        assert_eq!(entries[1].name, "report.pdf");
        assert!(!entries[1].is_dir);
        assert_eq!(entries[1].size, 4096);
    }

    #[test]
    fn test_parse_unix_ls_lines() {
        let base = parse_remote_uri("sftp://host/home/user").unwrap();
        let sample = "\
total 12
drwxr-xr-x 2 user user 4096 Dec 01 10:00 projects
-rw-r--r-- 1 user user 2048 Dec 01 10:05 readme.md
drwxr-xr-x 2 user user 4096 Dec 01 09:00 .
";
        let entries = parse_unix_ls_lines(sample, &base);
        assert_eq!(entries.len(), 2);
        assert!(entries[0].is_dir);
        assert_eq!(entries[0].name, "projects");
        assert!(!entries[1].is_dir);
        assert_eq!(entries[1].size, 2048);
    }

    #[test]
    fn test_parse_s3_ls_lines() {
        let base = parse_remote_uri("s3://bucket/data/").unwrap();
        let sample = "\
                           PRE backups/
2026-12-01 12:34:56      12345 archive.tar.gz
";
        let entries = parse_s3_ls_lines(sample, &base);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].name, "backups");
        assert!(entries[0].is_dir);
        assert_eq!(entries[1].name, "archive.tar.gz");
        assert_eq!(entries[1].size, 12345);
    }

    #[test]
    fn test_parse_rclone_uri() {
        assert!(is_remote_uri("rclone://gdrive/Docs/report.pdf"));
        let uri = parse_remote_uri("rclone://gdrive/Docs/report.pdf").unwrap();
        assert_eq!(uri.scheme, RemoteScheme::Rclone);
        assert_eq!(uri.host, "gdrive");
        assert_eq!(uri.path, "/Docs/report.pdf");
    }
}
