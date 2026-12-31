use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[cfg(windows)]
use windows::core::GUID;
#[cfg(windows)]
use windows::Win32::UI::Shell::{SHGetKnownFolderPath, KNOWN_FOLDER_FLAG};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct FilesPath(PathBuf);

impl Default for FilesPath {
    fn default() -> Self {
        Self(PathBuf::new())
    }
}

// GUIDs for known folders (Windows API)
#[cfg(windows)]
pub mod known_folders {
    pub use windows::Win32::UI::Shell::{
        FOLDERID_ComputerFolder as FOLDERID_BUILDS, FOLDERID_Documents as FOLDERID_DOCUMENTS,
        FOLDERID_Music as FOLDERID_MUSIC, FOLDERID_NetworkFolder as FOLDERID_NETWORK_HOOD,
        FOLDERID_Pictures as FOLDERID_PICTURES, FOLDERID_RecycleBinFolder as FOLDERID_RECYCLE_BIN,
        FOLDERID_Videos as FOLDERID_VIDEOS,
    };
}

impl FilesPath {
    pub fn new<P: AsRef<Path>>(path: P) -> Self {
        Self(path.as_ref().to_path_buf())
    }

    pub fn as_path(&self) -> &Path {
        &self.0
    }

    #[allow(dead_code)]
    pub fn canonicalize(&self) -> anyhow::Result<Self> {
        let path = dunce::canonicalize(self.as_path())?;
        Ok(Self(path))
    }

    #[cfg(windows)]
    pub fn resolve_known_folder(folder_id: &GUID) -> anyhow::Result<Self> {
        unsafe {
            let path_ptr = SHGetKnownFolderPath(folder_id, KNOWN_FOLDER_FLAG(0), None)?;
            let path_str = path_ptr.to_string();
            windows::Win32::System::Com::CoTaskMemFree(Some(path_ptr.as_ptr() as *const _));
            Ok(Self::new(PathBuf::from(path_str?)))
        }
    }

    pub fn ancestors(&self) -> Vec<Self> {
        let mut res = Vec::new();
        let mut current = Some(self.as_path());
        while let Some(path) = current {
            let path_str = path.to_string_lossy();
            // Skip empty paths (e.g., parent of Windows root drive C:\)
            if !path_str.is_empty() {
                res.push(Self::new(path));
            }
            current = path.parent();
        }
        res.reverse();
        res
    }

    pub fn parent(&self) -> Option<Self> {
        self.0.parent().map(Self::new)
    }

    pub fn file_name(&self) -> Option<Self> {
        self.0.file_name().map(Self::new)
    }

    pub fn to_string_lossy(&self) -> std::borrow::Cow<'_, str> {
        self.0.to_string_lossy()
    }

    pub fn is_namespace_path(&self) -> bool {
        let s = self.to_string_lossy();
        let lower = s.to_ascii_lowercase();
        lower.starts_with("shell:")
            || lower.starts_with("::{")
            || lower.starts_with("ftp://")
            || lower.starts_with("sftp://")
            || lower.starts_with("smb://")
            || lower.starts_with("mtp://")
            || lower.starts_with("wsl://")
            || lower.starts_with("tag://")
            || lower.starts_with("home") && lower == "home"
    }

    pub fn resolve_shell_path(&self) -> anyhow::Result<Self> {
        let s = self.to_string_lossy();
        if !s.starts_with("shell:") {
            return Err(anyhow::anyhow!("Not a shell namespace path"));
        }

        let folder_name = &s[6..];
        #[cfg(windows)]
        {
            let folder_id = match folder_name {
                "RecycleBinFolder" => &known_folders::FOLDERID_RECYCLE_BIN,
                "MyComputerFolder" => &known_folders::FOLDERID_BUILDS,
                "NetworkPlacesFolder" => &known_folders::FOLDERID_NETWORK_HOOD,
                "Documents" => &known_folders::FOLDERID_DOCUMENTS,
                "Pictures" => &known_folders::FOLDERID_PICTURES,
                "Music" => &known_folders::FOLDERID_MUSIC,
                "Videos" => &known_folders::FOLDERID_VIDEOS,
                _ => return Err(anyhow::anyhow!("Unsupported shell folder: {}", folder_name)),
            };
            Self::resolve_known_folder(folder_id)
        }
        #[cfg(not(windows))]
        {
            let resolved = match folder_name {
                "Documents" => dirs::document_dir(),
                "Pictures" => dirs::picture_dir(),
                "Music" => dirs::audio_dir(),
                "Videos" => dirs::video_dir(),
                "MyComputerFolder" => Some(PathBuf::from("/")),
                _ => None,
            };
            resolved
                .map(Self::new)
                .ok_or_else(|| anyhow::anyhow!("Unsupported shell folder: {}", folder_name))
        }
    }
}

impl From<PathBuf> for FilesPath {
    fn from(path: PathBuf) -> Self {
        Self(path)
    }
}

impl From<&str> for FilesPath {
    fn from(s: &str) -> Self {
        Self(PathBuf::from(s))
    }
}

/// Directory for cached icon PNG files
pub fn icons_cache_dir() -> PathBuf {
    static ICON_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    ICON_DIR
        .get_or_init(|| {
            let dir = std::env::temp_dir().join("files-rs-icons");
            let _ = std::fs::create_dir_all(&dir);
            dir
        })
        .clone()
}

/// Disk cache filename for a path's extracted thumbnail/icon PNG.
/// Keyed by a hash of the FULL path: sanitized bare filenames collide
/// across folders (C:\a\doc.pdf vs D:\b\doc.pdf shared one PNG) and go
/// stale silently. Old un-hashed files are simply orphaned, never read.
pub fn disk_cache_key(path: &FilesPath) -> String {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let s = path.to_string_lossy();
    let stem: String = s
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("item")
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '.' || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(48)
        .collect();
    let mut h = DefaultHasher::new();
    s.hash(&mut h);
    format!("{}_{:016x}", stem, h.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use tempfile::tempdir;

    #[test]
    fn test_new_path() {
        let p = FilesPath::new("test/path");
        assert_eq!(p.as_path(), Path::new("test/path"));
    }

    #[test]
    fn test_is_namespace() {
        let p = FilesPath::new("shell:MyFolder");
        assert!(p.is_namespace_path());

        let p2 = FilesPath::new(r"C:\Users\Test");
        assert!(!p2.is_namespace_path());
    }

    #[test]
    fn test_canonicalize() -> anyhow::Result<()> {
        let dir = tempdir()?;
        let file_path = dir.path().join("test_file.txt");
        File::create(&file_path)?;

        let fs_path = FilesPath::new(file_path);
        let canonical = fs_path.canonicalize()?;
        let expected = dunce::canonicalize(fs_path.as_path())?;

        assert_eq!(canonical.as_path(), expected.as_path());
        assert!(canonical.as_path().ends_with("test_file.txt"));
        Ok(())
    }
}
