use crate::core::path_util::FilesPath;
use anyhow::Result;

pub struct DesktopIniService;

impl DesktopIniService {
    /// Reads the desktop.ini file for a folder to find custom icons or localized names
    pub async fn read_folder_customization(path: &FilesPath) -> Result<Option<String>> {
        let primary = path.as_path().join("desktop.ini");
        let legacy = path.as_path().join(".desktop.ini");
        let ini_path = if primary.exists() {
            primary
        } else if legacy.exists() {
            legacy
        } else {
            return Ok(None);
        };

        let bytes = tokio::fs::read(ini_path).await?;
        let content = if bytes.starts_with(&[0xFF, 0xFE]) {
            let u16s: Vec<u16> = bytes[2..]
                .as_chunks::<2>().0.iter()
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            String::from_utf16_lossy(&u16s)
        } else {
            String::from_utf8_lossy(&bytes).into_owned()
        };
        Ok(Some(content))
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::TempDir;

    #[tokio::test]
    async fn test_read_folder_customization_nonexistent() {
        let temp_dir = TempDir::new().unwrap();
        let path = FilesPath::new(temp_dir.path().to_str().unwrap());
        let result = DesktopIniService::read_folder_customization(&path).await;
        assert!(result.is_ok());
        assert!(result.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_read_folder_customization_with_file() {
        let temp_dir = TempDir::new().unwrap();
        let ini_path = temp_dir.path().join(".desktop.ini");

        let mut file = std::fs::File::create(&ini_path).unwrap();
        writeln!(file, "[.ShellClassInfo]").unwrap();
        writeln!(file, "IconResource=C:\\\\test.ico").unwrap();

        let path = FilesPath::new(temp_dir.path().to_str().unwrap());
        let result = DesktopIniService::read_folder_customization(&path).await;
        assert!(result.is_ok());
        assert!(result.unwrap().is_some());
    }
}
