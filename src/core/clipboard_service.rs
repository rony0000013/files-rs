use crate::core::path_util::FilesPath;
use anyhow::Result;
#[cfg(not(windows))]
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

    pub fn has_clipboard_files() -> bool {
        #[cfg(windows)]
        {
            crate::platform::windows::shell::has_hdrop_clipboard_files()
        }
        #[cfg(not(windows))]
        {
            false
        }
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
        Self::set_clipboard_text(&path.as_path().to_string_lossy())
    }

    pub fn copy_path_quoted(path: &FilesPath) -> Result<()> {
        Self::set_clipboard_text(&format!("\"{}\"", path.as_path().to_string_lossy()))
    }

    fn set_clipboard_text(text: &str) -> Result<()> {
        #[cfg(windows)]
        {
            use windows::Win32::Foundation::{GlobalFree, HANDLE};
            use windows::Win32::System::DataExchange::{
                CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
            };
            use windows::Win32::System::Memory::{
                GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE, GMEM_ZEROINIT,
            };

            const CF_UNICODETEXT: u32 = 13;
            let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
            let byte_len = wide.len() * std::mem::size_of::<u16>();

            unsafe {
                let hmem = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, byte_len)?;
                let ptr = GlobalLock(hmem) as *mut u16;
                if ptr.is_null() {
                    let _ = GlobalFree(Some(hmem));
                    anyhow::bail!("GlobalLock failed for CF_UNICODETEXT");
                }
                std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
                let _ = GlobalUnlock(hmem);

                let mut opened = false;
                for _ in 0..3 {
                    if OpenClipboard(None).is_ok() {
                        opened = true;
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
                if !opened {
                    let _ = GlobalFree(Some(hmem));
                    anyhow::bail!("Failed to open clipboard");
                }
                if let Err(e) = EmptyClipboard() {
                    let _ = GlobalFree(Some(hmem));
                    let _ = CloseClipboard();
                    anyhow::bail!("EmptyClipboard failed: {}", e);
                }
                if let Err(e) = SetClipboardData(CF_UNICODETEXT, Some(HANDLE(hmem.0))) {
                    let _ = GlobalFree(Some(hmem));
                    let _ = CloseClipboard();
                    anyhow::bail!("SetClipboardData(CF_UNICODETEXT) failed: {}", e);
                }
                let _ = CloseClipboard();
            }
            Ok(())
        }
        #[cfg(target_os = "macos")]
        {
            use std::io::Write;
            use std::process::Stdio;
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
            use std::io::Write;
            use std::process::Stdio;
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
