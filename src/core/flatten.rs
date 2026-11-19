use crate::core::path_util::FilesPath;
use anyhow::Result;
use std::fs;

pub struct FolderFlattenService;

impl FolderFlattenService {
    pub async fn flatten(folder: &FilesPath) -> Result<()> {
        Self::flatten_recursive(folder.as_path())
    }

    fn flatten_recursive(folder: &std::path::Path) -> Result<()> {
        Self::flatten_into_root(folder, folder)
    }

    fn flatten_into_root(root: &std::path::Path, dir: &std::path::Path) -> Result<()> {
        let entries = fs::read_dir(dir)?;
        for entry in entries {
            let entry = entry?;
            let ft = entry.file_type()?;
            let path = entry.path();
            if ft.is_dir() {
                Self::flatten_into_root(root, &path)?;
                let _ = fs::remove_dir(&path);
            } else if dir != root {
                let dest = Self::unique_dest(root, &entry.file_name(), None);
                fs::rename(&path, dest)?;
            }
        }
        Ok(())
    }

    fn unique_dest(
        root: &std::path::Path,
        file_name: &std::ffi::OsStr,
        suffix: Option<&str>,
    ) -> std::path::PathBuf {
        let initial = root.join(file_name);
        if initial.symlink_metadata().is_err() {
            return initial;
        }
        let name = file_name.to_string_lossy();
        let (stem, ext) = match name.rsplit_once('.') {
            Some((s, e)) if !s.is_empty() => (s.to_string(), Some(e.to_string())),
            _ => (name.to_string(), None),
        };
        if let Some(sfx) = suffix {
            let with_sfx = match &ext {
                Some(e) => root.join(format!("{}_{}.{}", stem, sfx, e)),
                None => root.join(format!("{}_{}", stem, sfx)),
            };
            if with_sfx.symlink_metadata().is_err() {
                return with_sfx;
            }
            for i in 2usize..=100_000 {
                let candidate = match &ext {
                    Some(e) => root.join(format!("{}_{}_{}.{}", stem, sfx, i, e)),
                    None => root.join(format!("{}_{}_{}", stem, sfx, i)),
                };
                if candidate.symlink_metadata().is_err() {
                    return candidate;
                }
            }
        }
        for i in 1usize..=100_000 {
            let candidate = match &ext {
                Some(e) => root.join(format!("{} ({}).{}", stem, i, e)),
                None => root.join(format!("{} ({})", stem, i)),
            };
            if candidate.symlink_metadata().is_err() {
                return candidate;
            }
        }
        initial
    }

    /// Flatten with conflict resolution - adds suffix if file exists
    pub async fn flatten_with_conflicts(
        folder: &FilesPath,
        suffix: &str,
    ) -> Result<Vec<(String, String)>> {
        let mut moved = Vec::new();
        Self::flatten_conflicts_recursive(folder.as_path(), folder.as_path(), suffix, &mut moved)?;
        Ok(moved)
    }

    fn flatten_conflicts_recursive(
        root: &std::path::Path,
        dir: &std::path::Path,
        suffix: &str,
        moved: &mut Vec<(String, String)>,
    ) -> Result<()> {
        let entries = fs::read_dir(dir)?;
        for entry in entries {
            let entry = entry?;
            let ft = entry.file_type()?;
            let path = entry.path();
            if ft.is_dir() {
                Self::flatten_conflicts_recursive(root, &path, suffix, moved)?;
                let _ = fs::remove_dir(&path);
            } else if dir != root {
                let file_name = entry.file_name();
                let dest = Self::unique_dest(root, &file_name, Some(suffix));
                let old_name = file_name.to_string_lossy().to_string();
                let new_name = dest
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| old_name.clone());
                fs::rename(&path, &dest)?;
                moved.push((old_name, new_name));
            }
        }
        Ok(())
    }

    /// Preview what would be flattened (dry run)
    pub fn preview_flatten(folder: &FilesPath) -> Result<Vec<(String, String)>> {
        let mut results = Vec::new();
        Self::preview_flatten_recursive(folder.as_path(), folder.as_path(), &mut results)?;
        Ok(results)
    }

    fn preview_flatten_recursive(
        root: &std::path::Path,
        dir: &std::path::Path,
        results: &mut Vec<(String, String)>,
    ) -> Result<()> {
        let entries = fs::read_dir(dir)?;
        for entry in entries {
            let entry = entry?;
            let ft = entry.file_type()?;
            let path = entry.path();
            if ft.is_dir() {
                Self::preview_flatten_recursive(root, &path, results)?;
            } else if dir != root {
                let rel_parent = dir
                    .strip_prefix(root)
                    .unwrap_or(dir)
                    .to_string_lossy()
                    .to_string();
                let file_name = entry.file_name().to_string_lossy().to_string();
                results.push((rel_parent, file_name));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    async fn test_flatten_basic() -> Result<()> {
        let dir = tempdir()?;

        // Create a subfolder with files
        let subfolder = dir.path().join("subfolder");
        fs::create_dir(&subfolder)?;

        let file1 = subfolder.join("file1.txt");
        let file2 = subfolder.join("file2.txt");
        fs::write(&file1, "content1")?;
        fs::write(&file2, "content2")?;

        // Also add a file directly in root (should remain)
        let root_file = dir.path().join("root_file.txt");
        fs::write(&root_file, "root content")?;

        let folder = FilesPath::new(dir.path());
        FolderFlattenService::flatten(&folder).await?;

        // Subfolder should be gone
        assert!(!subfolder.exists());

        // Files should be moved to root
        assert!(dir.path().join("file1.txt").exists());
        assert!(dir.path().join("file2.txt").exists());

        // Root file should remain
        assert!(root_file.exists());

        Ok(())
    }

    #[tokio::test]
    async fn test_flatten_with_conflicts() -> Result<()> {
        let dir = tempdir()?;

        // Create a file that will conflict
        let existing_file = dir.path().join("existing.txt");
        fs::write(&existing_file, "existing content")?;

        // Create a subfolder with same-named file
        let subfolder = dir.path().join("subfolder");
        fs::create_dir(&subfolder)?;
        let conflicting_file = subfolder.join("existing.txt");
        fs::write(&conflicting_file, "new content")?;

        let folder = FilesPath::new(dir.path());
        let moved = FolderFlattenService::flatten_with_conflicts(&folder, "moved").await?;

        // Check the conflict resolution
        assert_eq!(moved.len(), 1);
        assert_eq!(moved[0].0, "existing.txt");
        assert_eq!(moved[0].1, "existing_moved.txt");

        // Original file should still exist
        assert!(existing_file.exists());

        // New file should be created with suffix
        assert!(dir.path().join("existing_moved.txt").exists());

        Ok(())
    }

    #[test]
    fn test_preview_flatten() -> Result<()> {
        let dir = tempdir()?;

        // Create a subfolder with files
        let subfolder = dir.path().join("documents");
        fs::create_dir(&subfolder)?;
        fs::write(subfolder.join("file1.txt"), "1")?;
        fs::write(subfolder.join("file2.txt"), "2")?;

        // Create another subfolder
        let subfolder2 = dir.path().join("images");
        fs::create_dir(&subfolder2)?;
        fs::write(subfolder2.join("photo.jpg"), "3")?;

        let folder = FilesPath::new(dir.path());
        let preview = FolderFlattenService::preview_flatten(&folder)?;

        assert_eq!(preview.len(), 3);

        // Check that we get source folder name and filename pairs
        let doc_files: Vec<_> = preview
            .iter()
            .filter(|(src, _)| src == "documents")
            .collect();
        assert_eq!(doc_files.len(), 2);

        let image_files: Vec<_> = preview.iter().filter(|(src, _)| src == "images").collect();
        assert_eq!(image_files.len(), 1);

        // Files should NOT be actually moved (preview mode)
        assert!(subfolder.exists());
        assert!(subfolder.join("file1.txt").exists());

        Ok(())
    }

    #[tokio::test]
    async fn test_flatten_nested_subfolders() -> Result<()> {
        let dir = tempdir()?;

        // Create nested subfolders
        let level1 = dir.path().join("level1");
        fs::create_dir(&level1)?;
        let level2 = level1.join("level2");
        fs::create_dir(&level2)?;

        fs::write(level2.join("nested_file.txt"), "content")?;

        let folder = FilesPath::new(dir.path());
        FolderFlattenService::flatten(&folder).await?;

        // Only level1 content should move, level2 should be removed
        assert!(!level2.exists());
        assert!(!level1.exists());
        assert!(dir.path().join("nested_file.txt").exists());

        Ok(())
    }
}
