use crate::core::path_util::FilesPath;
use anyhow::{anyhow, Result};
use std::fs;

pub struct AdsService;

impl AdsService {
    fn validate_stream_name(stream_name: &str) -> Result<&str> {
        let trimmed = stream_name.strip_prefix(':').unwrap_or(stream_name);
        if trimmed.is_empty()
            || trimmed.contains(':')
            || trimmed.contains('/')
            || trimmed.contains('\\')
            || trimmed.contains('\0')
        {
            return Err(anyhow!("Invalid NTFS alternate data stream name: {:?}", stream_name));
        }
        Ok(trimmed)
    }

    /// Reads content from a specific NTFS Alternate Data Stream
    pub async fn read_stream(path: &FilesPath, stream_name: &str) -> Result<Vec<u8>> {
        #[cfg(not(windows))]
        {
            let _ = (path, stream_name);
            return Err(anyhow!("NTFS Alternate Data Streams are only supported on Windows"));
        }
        #[cfg(windows)]
        {
            let clean = Self::validate_stream_name(stream_name)?.to_string();
            let stream_path = format!("{}:{}", path.as_path().to_string_lossy(), clean);
            let data = tokio::task::spawn_blocking(move || fs::read(stream_path)).await??;
            Ok(data)
        }
    }

    /// Writes content to a specific NTFS Alternate Data Stream
    pub async fn write_stream(path: &FilesPath, stream_name: &str, data: &[u8]) -> Result<()> {
        #[cfg(not(windows))]
        {
            let _ = (path, stream_name, data);
            return Err(anyhow!("NTFS Alternate Data Streams are only supported on Windows"));
        }
        #[cfg(windows)]
        {
            let clean = Self::validate_stream_name(stream_name)?.to_string();
            let stream_path = format!("{}:{}", path.as_path().to_string_lossy(), clean);
            let owned = data.to_vec();
            tokio::task::spawn_blocking(move || fs::write(stream_path, owned)).await??;
            Ok(())
        }
    }

    /// Lists all streams for a file (requires Win32 API, scaffolded here)
    pub async fn list_streams(_path: &FilesPath) -> Result<Vec<String>> {
        // In a full implementation, this would use `FindFirstStreamW` / `FindNextStreamW`
        // For now, we return a stub or use a known common stream if applicable
        Err(anyhow!(
            "Listing NTFS streams requires Win32 FindFirstStreamW implementation"
        ))
    }

    /// Checks if ADS is supported on the current filesystem (NTFS only)
    pub fn is_supported(path: &FilesPath) -> bool {
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::ffi::OsStrExt;
            use std::path::{Component, Prefix};

            let abs = std::fs::canonicalize(path.as_path())
                .unwrap_or_else(|_| path.as_path().to_path_buf());
            let root_path: Option<String> = match abs.components().next() {
                Some(Component::Prefix(p)) => match p.kind() {
                    Prefix::Disk(d) | Prefix::VerbatimDisk(d) => {
                        Some(format!("{}:\\", (d as char).to_ascii_uppercase()))
                    }
                    Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
                        Some(format!(
                            "\\\\{}\\{}\\",
                            server.to_string_lossy(),
                            share.to_string_lossy()
                        ))
                    }
                    _ => None,
                },
                _ => None,
            };
            let wide: Vec<u16> = root_path
                .as_deref()
                .map(|r| r.encode_utf16().chain(std::iter::once(0)).collect())
                .unwrap_or_else(|| {
                    std::path::Path::new(path.as_path())
                        .as_os_str()
                        .encode_wide()
                        .chain(std::iter::once(0))
                        .collect()
                });

            let mut vol_name = [0u16; 256];
            let mut vol_serial = 0u32;
            let mut max_comp = 0u32;
            let mut fs_flags = 0u32;
            let mut fs_name = [0u16; 256];

            // SAFETY: wide is null-terminated, buffers are stack-allocated
            let ok = unsafe {
                windows::Win32::Storage::FileSystem::GetVolumeInformationW(
                    windows::core::PCWSTR(wide.as_ptr()),
                    Some(&mut vol_name),
                    Some(&mut vol_serial),
                    Some(&mut max_comp),
                    Some(&mut fs_flags),
                    Some(&mut fs_name),
                )
                .is_ok()
            };

            if ok {
                const FILE_NAMED_STREAMS: u32 = 0x0004_0000;
                if (fs_flags & FILE_NAMED_STREAMS) != 0 {
                    return true;
                }
                let fs: String = fs_name
                    .iter()
                    .take_while(|&&c| c != 0)
                    .filter_map(|&c| char::from_u32(c as u32))
                    .collect();
                return fs.eq_ignore_ascii_case("NTFS");
            }
            false
        }

        #[cfg(not(target_os = "windows"))]
        {
            let _ = path;
            false
        }
    }

    /// Gets the stream path format string (for reference)
    pub fn stream_path(path: &FilesPath, stream_name: &str) -> String {
        format!("{}:{}", path.as_path().to_string_lossy(), stream_name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    #[cfg(windows)] // ADS only works on Windows NTFS
    async fn test_write_and_read_stream() -> Result<()> {
        let dir = tempdir()?;
        let file_path = dir.path().join("test.txt");
        std::fs::write(&file_path, "Main content")?;

        let files_path = FilesPath::new(&file_path);

        // Write to ADS
        let stream_data = b"Stream content";
        AdsService::write_stream(&files_path, "test_stream", stream_data).await?;

        // Read from ADS
        let read_data = AdsService::read_stream(&files_path, "test_stream").await?;
        assert_eq!(read_data, stream_data);

        Ok(())
    }

    #[tokio::test]
    #[cfg(windows)] // ADS only works on Windows NTFS
    async fn test_read_nonexistent_stream() -> Result<()> {
        let dir = tempdir()?;
        let file_path = dir.path().join("test.txt");
        std::fs::write(&file_path, "Main content")?;

        let files_path = FilesPath::new(&file_path);

        // Try to read non-existent stream
        let result = AdsService::read_stream(&files_path, "nonexistent").await;
        assert!(result.is_err());

        Ok(())
    }

    #[test]
    fn test_stream_path_format() {
        let dir = tempdir().unwrap();
        let file_path = dir.path().join("test.txt");
        let files_path = FilesPath::new(&file_path);

        let stream_path = AdsService::stream_path(&files_path, "mystream");

        // Path should be in format "filename:streamname"
        assert!(stream_path.contains(":mystream"));
    }

    #[test]
    fn test_is_supported_on_ntfs() {
        let dir = tempdir().unwrap();
        let file_path = dir.path().join("test.txt");
        std::fs::write(&file_path, "test").unwrap();

        let files_path = FilesPath::new(&file_path);

        // On Linux/WSL (typically not NTFS), this should return false
        // On real Windows NTFS, this would return true
        let supported = AdsService::is_supported(&files_path);

        // Log the result for debugging
        println!("ADS supported on {:?}: {}", dir.path(), supported);

        // This test just verifies the function doesn't panic
        // Actual result depends on filesystem type
    }

    #[tokio::test]
    async fn test_list_streams_returns_error() -> Result<()> {
        let dir = tempdir()?;
        let file_path = dir.path().join("test.txt");
        std::fs::write(&file_path, "content")?;

        let files_path = FilesPath::new(&file_path);

        // list_streams should return an error (not implemented yet)
        let result = AdsService::list_streams(&files_path).await;
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("FindFirstStreamW"));

        Ok(())
    }

    #[tokio::test]
    #[cfg(windows)] // ADS only works on Windows NTFS
    async fn test_write_multiple_streams() -> Result<()> {
        let dir = tempdir()?;
        let file_path = dir.path().join("test.txt");
        std::fs::write(&file_path, "Main content")?;

        let files_path = FilesPath::new(&file_path);

        // Write multiple streams
        AdsService::write_stream(&files_path, "stream1", b"Content 1").await?;
        AdsService::write_stream(&files_path, "stream2", b"Content 2").await?;

        // Verify both streams can be read independently
        let data1 = AdsService::read_stream(&files_path, "stream1").await?;
        let data2 = AdsService::read_stream(&files_path, "stream2").await?;

        assert_eq!(data1, b"Content 1");
        assert_eq!(data2, b"Content 2");

        // Main file content should be unchanged
        let main_content = std::fs::read(&file_path)?;
        assert_eq!(main_content, b"Main content");

        Ok(())
    }
}
