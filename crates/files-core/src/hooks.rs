//! Sandboxed shell/script hooks for custom context-menu actions and Inspector rows.

use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Where a [`CustomHook`] is surfaced in the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HookKind {
    /// Appears in the right-click context menu for matching files/folders.
    #[default]
    ContextAction,
    /// Runs to populate a custom metadata row inside the Details/Inspector pane.
    InspectorRow,
}

/// User-defined shell hook executed off-thread with a strict timeout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomHook {
    pub name: String,
    pub command: String,
    /// Empty means match all files/folders; otherwise lowercase extensions without leading dot.
    #[serde(default)]
    pub extensions: Vec<String>,
    #[serde(default)]
    pub kind: HookKind,
    #[serde(default = "default_timeout_ms")]
    pub timeout_ms: u64,
}

fn default_timeout_ms() -> u64 {
    3_000
}

impl CustomHook {
    /// Returns `true` if this hook applies to `path` based on configured extensions.
    pub fn matches_path(&self, path: &Path) -> bool {
        if self.extensions.is_empty() {
            return true;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            return false;
        };
        self.extensions
            .iter()
            .any(|e| e.trim().trim_start_matches('.').eq_ignore_ascii_case(ext))
    }

    /// Expand `{path}`, `{dir}`, `{name}`, and `{ext}` placeholders in `command`.
    pub fn expand_command(&self, path: &Path) -> String {
        let path_str = path.to_string_lossy();
        let dir_str = path
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let name_str = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let ext_str = path
            .extension()
            .map(|e| e.to_string_lossy().into_owned())
            .unwrap_or_default();

        self.command
            .replace("{path}", &path_str)
            .replace("{dir}", &dir_str)
            .replace("{name}", &name_str)
            .replace("{ext}", &ext_str)
    }

    /// Execute this hook synchronously with a timeout bound. Always call from a background thread.
    pub fn execute_for_path(&self, path: &Path) -> Result<String, String> {
        let expanded = self.expand_command(path);
        let timeout = Duration::from_millis(self.timeout_ms.clamp(250, 30_000));

        #[cfg(windows)]
        let mut cmd = {
            use std::os::windows::process::CommandExt;
            let mut c = Command::new("cmd");
            c.args(["/C", &expanded]).creation_flags(0x0800_0000); // CREATE_NO_WINDOW
            c
        };
        #[cfg(not(windows))]
        let mut cmd = {
            let mut c = Command::new("sh");
            c.args(["-c", &expanded]);
            c
        };

        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Failed to spawn hook '{}': {e}", self.name))?;

        let start = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(_)) => {
                    let out = child
                        .wait_with_output()
                        .map_err(|e| format!("Hook '{}' output error: {e}", self.name))?;
                    if out.status.success() {
                        return Ok(String::from_utf8_lossy(&out.stdout).trim().to_string());
                    }
                    let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    return Err(if err.is_empty() {
                        format!("Hook '{}' exited with {}", self.name, out.status)
                    } else {
                        err
                    });
                }
                Ok(None) => {
                    if start.elapsed() >= timeout {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(format!("Hook '{}' timed out after {} ms", self.name, timeout.as_millis()));
                    }
                    std::thread::sleep(Duration::from_millis(25));
                }
                Err(e) => return Err(format!("Hook '{}' wait error: {e}", self.name)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_matches_path_extensions() {
        let hook = CustomHook {
            name: "Media info".to_string(),
            command: "echo {path}".to_string(),
            extensions: vec!["mp4".to_string(), ".mkv".to_string()],
            kind: HookKind::ContextAction,
            timeout_ms: 1000,
        };
        assert!(hook.matches_path(Path::new("movie.MP4")));
        assert!(hook.matches_path(Path::new("clip.mkv")));
        assert!(!hook.matches_path(Path::new("notes.txt")));

        let all = CustomHook {
            extensions: Vec::new(),
            ..hook
        };
        assert!(all.matches_path(Path::new("notes.txt")));
    }

    #[test]
    fn test_expand_command_placeholders() {
        let hook = CustomHook {
            name: "Test".to_string(),
            command: "tool \"{path}\" --dir \"{dir}\" --name \"{name}\" --ext {ext}".to_string(),
            extensions: Vec::new(),
            kind: HookKind::InspectorRow,
            timeout_ms: 1000,
        };
        let p = Path::new("dir_a").join("report.pdf");
        let expanded = hook.expand_command(&p);
        assert!(expanded.contains("report.pdf"));
        assert!(expanded.contains("dir_a"));
        assert!(expanded.contains("--ext pdf"));
    }
}
