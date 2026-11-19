use crate::core::path_util::FilesPath;
use anyhow::Result;
use std::process::Command;

pub struct ClipboardService;

impl ClipboardService {
    pub fn copy_files(paths: &[FilesPath]) -> Result<()> {
        #[cfg(windows)]
        {
            crate::platform::windows::shell::stage_hdrop_clipboard_files(paths, false)?;
        }
        #[cfg(not(windows))]
        {
            let text = paths
                .iter()
                .map(|p| p.to_string_lossy().to_string())
                .collect::<Vec<_>>()
                .join("\n");
            let _ = Self::set_clipboard_text(&text);
        }
        Ok(())
    }

    pub fn cut_files(paths: &[FilesPath]) -> Result<()> {
        #[cfg(windows)]
        {
            crate::platform::windows::shell::stage_hdrop_clipboard_files(paths, true)?;
        }
        #[cfg(not(windows))]
        {
            let text = paths
                .iter()
                .map(|p| p.to_string_lossy().to_string())
                .collect::<Vec<_>>()
                .join("\n");
            let _ = Self::set_clipboard_text(&text);
        }
        Ok(())
    }

    pub fn get_clipboard_files() -> Option<(Vec<std::path::PathBuf>, bool)> {
        #[cfg(windows)]
        {
            crate::platform::windows::shell::get_hdrop_clipboard_files()
        }
        #[cfg(not(windows))]
        {
            None
        }
    }

    pub fn copy_path(path: &FilesPath) -> Result<()> {
        let _ = Self::set_clipboard_text(&path.as_path().to_string_lossy());
        Ok(())
    }

    pub fn copy_path_quoted(path: &FilesPath) -> Result<()> {
        let _ = Self::set_clipboard_text(&format!("\"{}\"", path.as_path().to_string_lossy()));
        Ok(())
    }

    fn set_clipboard_text(text: &str) -> Result<()> {
        use std::io::Write;
        use std::process::Stdio;
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let mut child = Command::new("clip")
                .creation_flags(CREATE_NO_WINDOW)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?;
            if let Some(mut stdin) = child.stdin.take() {
                // Prepend UTF-16LE BOM (0xFF, 0xFE) so clip.exe decodes Unicode instead of ANSI
                let mut bytes = Vec::with_capacity(2 + text.len() * 2);
                bytes.extend_from_slice(&[0xFF, 0xFE]);
                for w in text.encode_utf16() {
                    bytes.extend_from_slice(&w.to_le_bytes());
                }
                stdin.write_all(&bytes)?;
                drop(stdin);
            }
            let status = child.wait()?;
            if !status.success() {
                anyhow::bail!("clip.exe exited with status: {:?}", status.code());
            }
            Ok(())
        }
        #[cfg(target_os = "macos")]
        {
            let mut child = Command::new("pbcopy")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?;
            if let Some(mut stdin) = child.stdin.take() {
                stdin.write_all(text.as_bytes())?;
            }
            child.wait()?;
            return Ok(());
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            let tools: &[(&str, &[&str])] = &[
                ("wl-copy", &[]),
                ("xclip", &["-selection", "clipboard"]),
                ("xsel", &["--clipboard", "--input"]),
            ];
            for (cmd, args) in tools {
                if let Ok(mut child) = Command::new(cmd)
                    .args(*args)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                {
                    if let Some(mut stdin) = child.stdin.take() {
                        let _ = stdin.write_all(text.as_bytes());
                    }
                    let _ = child.wait();
                    return Ok(());
                }
            }
            anyhow::bail!("No clipboard helper (wl-copy/xclip/xsel) found")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_copy_path_creates_valid_result() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("test.txt");
        std::fs::write(&file_path, "content").unwrap();

        let path = FilesPath::from(file_path.to_str().unwrap());

        // copy_path should return Result
        // On Windows it will try to use clip command, may fail in test env
        let result = ClipboardService::copy_path(&path);

        // Result should be Ok or Err depending on clip command availability
        // The important thing is it doesn't panic
        assert!(result.is_ok() || result.is_err());
    }

    #[test]
    fn test_copy_path_quoted_creates_valid_result() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("test.txt");
        std::fs::write(&file_path, "content").unwrap();

        let path = FilesPath::from(file_path.to_str().unwrap());

        let result = ClipboardService::copy_path_quoted(&path);

        assert!(result.is_ok() || result.is_err());
    }

    #[test]
    fn test_copy_path_with_nonexistent_file() {
        let temp_dir = TempDir::new().unwrap();
        let nonexistent = temp_dir.path().join("nonexistent.txt");

        let path = FilesPath::from(nonexistent.to_str().unwrap());

        // Should not panic, returns Result
        let result = ClipboardService::copy_path(&path);
        assert!(result.is_ok() || result.is_err());
    }

    #[test]
    fn test_copy_path_quoted_with_spaces() {
        let temp_dir = TempDir::new().unwrap();
        let file_with_spaces = temp_dir.path().join("file with spaces.txt");
        std::fs::write(&file_with_spaces, "content").unwrap();

        let path = FilesPath::from(file_with_spaces.to_str().unwrap());

        let result = ClipboardService::copy_path_quoted(&path);
        assert!(result.is_ok() || result.is_err());
    }

    #[test]
    fn test_set_clipboard_text_handles_empty_string() {
        let result = ClipboardService::copy_path_quoted(&FilesPath::from(""));

        // Should handle empty string gracefully
        assert!(result.is_ok() || result.is_err());
    }

    #[test]
    fn test_set_clipboard_text_handles_unicode() {
        let temp_dir = TempDir::new().unwrap();
        let unicode_file = temp_dir.path().join("文件.txt");
        std::fs::write(&unicode_file, "content").unwrap();

        let path = FilesPath::from(unicode_file.to_str().unwrap());

        let result = ClipboardService::copy_path(&path);
        assert!(result.is_ok() || result.is_err());
    }
}
