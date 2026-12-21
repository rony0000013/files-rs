use crate::path_util::FilesPath;
use anyhow::Result;
use std::fs;

pub struct BulkRenameService;

impl BulkRenameService {
    fn validate_new_name(new_name: &str) -> Result<()> {
        if new_name.is_empty()
            || new_name == "."
            || new_name == ".."
            || new_name.contains('/')
            || new_name.contains('\\')
        {
            anyhow::bail!("Invalid renamed filename: {:?}", new_name);
        }
        Ok(())
    }

    pub async fn rename_with_pattern(
        items: &[FilesPath],
        pattern: &str,
        replacement: &str,
    ) -> Result<Vec<(FilesPath, FilesPath)>> {
        if pattern.is_empty() {
            anyhow::bail!("Rename pattern must not be empty");
        }
        let mut plan: Vec<(FilesPath, FilesPath)> = Vec::new();
        let mut planned_dests: std::collections::HashSet<std::path::PathBuf> =
            std::collections::HashSet::new();

        for item in items {
            let old_name = item
                .as_path()
                .file_name()
                .ok_or_else(|| anyhow::anyhow!("Invalid filename"))?
                .to_string_lossy();

            if old_name.contains(pattern) {
                let new_name = old_name.replace(pattern, replacement);
                Self::validate_new_name(&new_name)?;
                if new_name == old_name.as_ref() {
                    continue;
                }
                let mut new_path = item.as_path().to_path_buf();
                new_path.set_file_name(&new_name);
                if !planned_dests.insert(new_path.clone()) {
                    anyhow::bail!("Bulk rename collision for destination {:?}", new_path);
                }
                if new_path.symlink_metadata().is_ok() {
                    anyhow::bail!("Destination already exists: {:?}", new_path);
                }
                plan.push((item.clone(), FilesPath::new(new_path)));
            }
        }

        let mut completed: Vec<(FilesPath, FilesPath)> = Vec::with_capacity(plan.len());
        for (old_fp, new_fp) in plan {
            if let Err(e) = fs::rename(old_fp.as_path(), new_fp.as_path()) {
                for (prev_old, prev_new) in completed.into_iter().rev() {
                    let _ = fs::rename(prev_new.as_path(), prev_old.as_path());
                }
                return Err(e.into());
            }
            completed.push((old_fp, new_fp));
        }
        Ok(completed)
    }

    /// Renames a single file with pattern replacement
    pub async fn rename_single(
        path: &FilesPath,
        pattern: &str,
        replacement: &str,
    ) -> Result<FilesPath> {
        if pattern.is_empty() {
            anyhow::bail!("Rename pattern must not be empty");
        }
        let old_name = path
            .as_path()
            .file_name()
            .ok_or_else(|| anyhow::anyhow!("Invalid filename"))?
            .to_string_lossy();

        let new_name = old_name.replace(pattern, replacement);
        Self::validate_new_name(&new_name)?;
        if new_name == old_name.as_ref() {
            return Ok(path.clone());
        }
        let mut new_path = path.as_path().to_path_buf();
        new_path.set_file_name(new_name);
        if new_path.symlink_metadata().is_ok() {
            anyhow::bail!("Destination already exists: {:?}", new_path);
        }

        fs::rename(path.as_path(), &new_path)?;
        Ok(FilesPath::new(new_path))
    }

    /// Generates new names without actually renaming (dry run)
    pub fn preview_rename(
        items: &[FilesPath],
        pattern: &str,
        replacement: &str,
    ) -> Vec<(String, String)> {
        let mut results = Vec::new();
        for item in items {
            if let Some(old_name) = item.as_path().file_name() {
                let old_str = old_name.to_string_lossy();
                if old_str.contains(pattern) {
                    let new_name = old_str.replace(pattern, replacement);
                    results.push((old_str.to_string(), new_name));
                }
            }
        }
        results
    }

    /// `nomino`-style regex capture-group batch rename preview (`$1`, `$2`, `${name}`).
    pub fn preview_regex_rename(
        items: &[String],
        pattern: &str,
        replacement: &str,
    ) -> Result<Vec<(String, String)>> {
        let re = regex::Regex::new(pattern)?;
        let mut out = Vec::new();
        for name in items {
            if re.is_match(name) {
                let next = re.replace_all(name, replacement).into_owned();
                if next != *name {
                    out.push((name.clone(), next));
                }
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    async fn test_rename_single_basic() -> Result<()> {
        let dir = tempdir()?;
        let old_path = dir.path().join("test_old.txt");
        std::fs::write(&old_path, "content")?;

        let files_path = FilesPath::new(&old_path);
        let new_path = BulkRenameService::rename_single(&files_path, "old", "new").await?;

        assert!(!old_path.exists());
        assert!(new_path.as_path().exists());
        assert_eq!(
            new_path.as_path().file_name().unwrap().to_string_lossy(),
            "test_new.txt"
        );
        Ok(())
    }

    #[tokio::test]
    async fn test_rename_single_multiple_occurrences() -> Result<()> {
        let dir = tempdir()?;
        let old_path = dir.path().join("old_file_old_name.txt");
        std::fs::write(&old_path, "content")?;

        let files_path = FilesPath::new(&old_path);
        let new_path = BulkRenameService::rename_single(&files_path, "old", "new").await?;

        assert!(!old_path.exists());
        assert!(new_path.as_path().exists());
        assert_eq!(
            new_path.as_path().file_name().unwrap().to_string_lossy(),
            "new_file_new_name.txt"
        );
        Ok(())
    }

    #[tokio::test]
    async fn test_rename_with_pattern_basic() -> Result<()> {
        let dir = tempdir()?;

        // Create multiple test files
        let file1 = dir.path().join("doc_old.txt");
        let file2 = dir.path().join("report_old.txt");
        let file3 = dir.path().join("keep_me.txt"); // This one should NOT be renamed

        std::fs::write(&file1, "content1")?;
        std::fs::write(&file2, "content2")?;
        std::fs::write(&file3, "content3")?;

        let items = vec![
            FilesPath::new(&file1),
            FilesPath::new(&file2),
            FilesPath::new(&file3),
        ];

        let results = BulkRenameService::rename_with_pattern(&items, "old", "new").await?;

        // Should have renamed 2 files
        assert_eq!(results.len(), 2);

        // Verify old files gone and new files exist
        assert!(!file1.exists());
        assert!(!file2.exists());
        assert!(file3.exists()); // unchanged

        assert_eq!(
            results[0]
                .1
                .as_path()
                .file_name()
                .unwrap()
                .to_string_lossy(),
            "doc_new.txt"
        );
        assert_eq!(
            results[1]
                .1
                .as_path()
                .file_name()
                .unwrap()
                .to_string_lossy(),
            "report_new.txt"
        );
        Ok(())
    }

    #[tokio::test]
    async fn test_preview_rename() -> Result<()> {
        let dir = tempdir()?;

        let file1 = dir.path().join("test_old.txt");
        let file2 = dir.path().join("test_old_old.txt");
        let file3 = dir.path().join("test_new.txt"); // no match

        std::fs::write(&file1, "1")?;
        std::fs::write(&file2, "2")?;
        std::fs::write(&file3, "3")?;

        let items = vec![
            FilesPath::new(&file1),
            FilesPath::new(&file2),
            FilesPath::new(&file3),
        ];

        let preview = BulkRenameService::preview_rename(&items, "old", "new");

        assert_eq!(preview.len(), 2);
        assert_eq!(
            preview[0],
            ("test_old.txt".to_string(), "test_new.txt".to_string())
        );
        assert_eq!(
            preview[1],
            (
                "test_old_old.txt".to_string(),
                "test_new_new.txt".to_string()
            )
        );

        // Files should NOT be renamed (preview mode)
        assert!(file1.exists());
        assert!(file2.exists());
        assert!(file3.exists());

        Ok(())
    }

    #[test]
    fn test_preview_regex_capture_groups() {
        let items = vec![
            "IMG_2026_01.jpg".to_string(),
            "IMG_2026_02.jpg".to_string(),
            "notes.txt".to_string(),
        ];
        let out = BulkRenameService::preview_regex_rename(
            &items,
            r"IMG_(?P<year>\d{4})_(\d{2})\.jpg",
            "${year}-photo-$2.jpg",
        )
        .unwrap();
        assert_eq!(out.len(), 2);
        assert_eq!(out[0], ("IMG_2026_01.jpg".to_string(), "2026-photo-01.jpg".to_string()));
        assert_eq!(out[1], ("IMG_2026_02.jpg".to_string(), "2026-photo-02.jpg".to_string()));
    }

    #[test]
    fn test_preview_rename_empty_items() {
        let items: Vec<FilesPath> = vec![];
        let preview = BulkRenameService::preview_rename(&items, "old", "new");
        assert!(preview.is_empty());
    }

    #[test]
    fn test_preview_rename_no_matches() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("test.txt");
        std::fs::write(&file, "content").unwrap();

        let items = vec![FilesPath::new(&file)];
        let preview = BulkRenameService::preview_rename(&items, "old", "new");

        assert!(preview.is_empty());
        // File should be unchanged
        assert!(file.exists());
    }
}
