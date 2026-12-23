use crate::core::path_util::FilesPath;
use anyhow::{anyhow, Result};
use std::path::{Path, PathBuf};

pub struct UndoRedoManager {
    history: Vec<Box<dyn UndoableAction>>,
    redo_stack: Vec<Box<dyn UndoableAction>>,
}

pub trait UndoableAction: Send + Sync {
    fn execute(&self) -> Result<()>;
    fn undo(&self) -> Result<()>;
    fn name(&self) -> &str;
}

impl UndoRedoManager {
    pub fn new() -> Self {
        Self {
            history: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn perform(&mut self, action: Box<dyn UndoableAction>) -> Result<()> {
        action.execute()?;
        self.history.push(action);
        self.redo_stack.clear();
        Ok(())
    }

    /// Records an already-executed filesystem operation (such as an async copy,
    /// move, or trash delete) so the user can undo/redo it later.
    pub fn record_executed(&mut self, action: Box<dyn UndoableAction>) {
        self.history.push(action);
        self.redo_stack.clear();
    }

    pub fn undo(&mut self) -> Result<()> {
        if let Some(action) = self.history.pop() {
            match action.undo() {
                Ok(()) => {
                    self.redo_stack.push(action);
                    Ok(())
                }
                Err(e) => {
                    // Push action back to history so it's not lost
                    self.history.push(action);
                    Err(e)
                }
            }
        } else {
            Err(anyhow!("Nothing to undo"))
        }
    }

    pub fn redo(&mut self) -> Result<()> {
        if let Some(action) = self.redo_stack.pop() {
            match action.execute() {
                Ok(()) => {
                    self.history.push(action);
                    Ok(())
                }
                Err(e) => {
                    // Push action back to redo_stack so it's not lost
                    self.redo_stack.push(action);
                    Err(e)
                }
            }
        } else {
            Err(anyhow!("Nothing to redo"))
        }
    }

    /// Pops the next undoable action WITHOUT executing it, so the caller can
    /// run the blocking filesystem work off the UI thread and commit the
    /// outcome afterwards via [`Self::commit_undo_success`] /
    /// [`Self::commit_undo_failure`]. Returns `None` when history is empty.
    pub fn pop_undo_action(&mut self) -> Option<Box<dyn UndoableAction>> {
        self.history.pop()
    }

    /// Records a background-executed undo as successful (moves it to redo).
    pub fn commit_undo_success(&mut self, action: Box<dyn UndoableAction>) {
        self.redo_stack.push(action);
    }

    /// Returns a failed background undo to history so it is not lost.
    pub fn commit_undo_failure(&mut self, action: Box<dyn UndoableAction>) {
        self.history.push(action);
    }

    /// Pops the next redoable action WITHOUT executing it; commit via
    /// [`Self::commit_redo_success`] / [`Self::commit_redo_failure`].
    /// Returns `None` when the redo stack is empty.
    pub fn pop_redo_action(&mut self) -> Option<Box<dyn UndoableAction>> {
        self.redo_stack.pop()
    }

    /// Records a background-executed redo as successful (moves it to history).
    pub fn commit_redo_success(&mut self, action: Box<dyn UndoableAction>) {
        self.history.push(action);
    }

    /// Returns a failed background redo to the redo stack so it is not lost.
    pub fn commit_redo_failure(&mut self, action: Box<dyn UndoableAction>) {
        self.redo_stack.push(action);
    }
}

impl Default for UndoRedoManager {
    fn default() -> Self {
        Self::new()
    }
}

// --- Concrete Actions ---

pub struct RenameAction {
    pub old_path: FilesPath,
    pub new_path: FilesPath,
}

fn check_rename_dest_free(from: &Path, to: &Path) -> Result<()> {
    if to.symlink_metadata().is_ok() {
        let same_case_fold = cfg!(any(windows, target_os = "macos"))
            && from.to_string_lossy().eq_ignore_ascii_case(&to.to_string_lossy());
        if !same_case_fold {
            return Err(anyhow!("Destination already exists: {}", to.display()));
        }
    }
    Ok(())
}

impl UndoableAction for RenameAction {
    fn execute(&self) -> Result<()> {
        check_rename_dest_free(self.old_path.as_path(), self.new_path.as_path())?;
        std::fs::rename(self.old_path.as_path(), self.new_path.as_path())?;
        Ok(())
    }
    fn undo(&self) -> Result<()> {
        check_rename_dest_free(self.new_path.as_path(), self.old_path.as_path())?;
        std::fs::rename(self.new_path.as_path(), self.old_path.as_path())?;
        Ok(())
    }
    fn name(&self) -> &str {
        "Rename"
    }
}

pub struct CreateFolderAction {
    pub path: FilesPath,
}

impl UndoableAction for CreateFolderAction {
    fn execute(&self) -> Result<()> {
        std::fs::create_dir_all(self.path.as_path())?;
        Ok(())
    }
    fn undo(&self) -> Result<()> {
        std::fs::remove_dir(self.path.as_path())?;
        Ok(())
    }
    fn name(&self) -> &str {
        "Create Folder"
    }
}

/// Undo/Redo record for creating a new file or folder via Add Item.
pub struct CreateItemAction {
    pub path: FilesPath,
    pub is_folder: bool,
}

impl UndoableAction for CreateItemAction {
    fn execute(&self) -> Result<()> {
        let p = self.path.as_path();
        if self.is_folder {
            std::fs::create_dir_all(p)?;
        } else {
            if let Some(parent) = p.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(p)?;
        }
        Ok(())
    }

    fn undo(&self) -> Result<()> {
        let p = self.path.as_path();
        let Ok(meta) = p.symlink_metadata() else {
            return Ok(());
        };
        if meta.is_dir() && !meta.file_type().is_symlink() {
            std::fs::remove_dir(p)?;
        } else {
            std::fs::remove_file(p).or_else(|e| {
                if cfg!(windows) {
                    std::fs::remove_dir(p)
                } else {
                    Err(e)
                }
            })?;
        }
        Ok(())
    }

    fn name(&self) -> &str {
        if self.is_folder {
            "Create Folder"
        } else {
            "Create File"
        }
    }
}

/// Undo/Redo record for Copy/Paste and copy drag-drop transfers.
/// Each pair is `(source_path, created_dest_path)`.
pub struct CopyFilesAction {
    pub pairs: Vec<(PathBuf, PathBuf)>,
}

impl UndoableAction for CopyFilesAction {
    fn execute(&self) -> Result<()> {
        let mut created: Vec<&Path> = Vec::new();
        for (src, dst) in &self.pairs {
            if dst.symlink_metadata().is_ok() {
                for p in created.into_iter().rev() {
                    let _ = remove_path_sync(p);
                }
                return Err(anyhow!(
                    "Destination already exists when redoing copy: {}",
                    dst.display()
                ));
            }
            if let Err(e) = copy_path_recursive(src, dst) {
                for p in created.into_iter().rev() {
                    let _ = remove_path_sync(p);
                }
                return Err(e);
            }
            created.push(dst.as_path());
        }
        Ok(())
    }

    fn undo(&self) -> Result<()> {
        for (_, dst) in self.pairs.iter().rev() {
            remove_path_sync(dst)?;
        }
        Ok(())
    }

    fn name(&self) -> &str {
        "Copy"
    }
}

/// Undo/Redo record for Cut/Paste and move drag-drop transfers.
/// Each pair is `(original_source_path, moved_dest_path)`.
pub struct MoveFilesAction {
    pub pairs: Vec<(PathBuf, PathBuf)>,
}

impl UndoableAction for MoveFilesAction {
    fn execute(&self) -> Result<()> {
        let mut moved: Vec<(&Path, &Path)> = Vec::new();
        for (src, dst) in &self.pairs {
            if let Err(e) = move_path_sync(src, dst) {
                for (prev_src, prev_dst) in moved.into_iter().rev() {
                    let _ = move_path_sync(prev_dst, prev_src);
                }
                return Err(e);
            }
            moved.push((src.as_path(), dst.as_path()));
        }
        Ok(())
    }

    fn undo(&self) -> Result<()> {
        let mut restored: Vec<(&Path, &Path)> = Vec::new();
        for (src, dst) in self.pairs.iter().rev() {
            if let Err(e) = move_path_sync(dst, src) {
                for (prev_src, prev_dst) in restored.into_iter().rev() {
                    let _ = move_path_sync(prev_src, prev_dst);
                }
                return Err(e);
            }
            restored.push((src.as_path(), dst.as_path()));
        }
        Ok(())
    }

    fn name(&self) -> &str {
        "Move"
    }
}

/// Undo/Redo record for moving files/folders to the system Recycle Bin / Trash.
pub struct DeleteToTrashAction {
    pub paths: Vec<PathBuf>,
}

impl UndoableAction for DeleteToTrashAction {
    fn execute(&self) -> Result<()> {
        for p in &self.paths {
            if p.symlink_metadata().is_ok() {
                trash::delete(p).map_err(|e| anyhow!("{e}"))?;
            }
        }
        Ok(())
    }

    fn undo(&self) -> Result<()> {
        #[cfg(windows)]
        {
            for p in self.paths.iter().rev() {
                crate::platform::recycle_bin_service::RecycleBinService::restore_item_sync(
                    p,
                )?;
            }
            Ok(())
        }
        #[cfg(not(windows))]
        {
            Err(anyhow!(
                "Restoring trashed items programmatically is only supported on Windows"
            ))
        }
    }

    fn name(&self) -> &str {
        "Delete"
    }
}

fn remove_path_sync(path: &Path) -> Result<()> {
    let Ok(meta) = path.symlink_metadata() else {
        return Ok(());
    };
    if meta.file_type().is_symlink() {
        std::fs::remove_file(path).or_else(|e| {
            if cfg!(windows) {
                std::fs::remove_dir(path)
            } else {
                Err(e)
            }
        })?;
    } else if meta.is_dir() {
        std::fs::remove_dir_all(path)?;
    } else {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

fn copy_path_recursive(src: &Path, dst: &Path) -> Result<()> {
    let meta = std::fs::symlink_metadata(src)?;
    if meta.file_type().is_symlink() {
        let target = std::fs::read_link(src)?;
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent)?;
        }
        #[cfg(windows)]
        {
            if std::fs::metadata(src).map(|m| m.is_dir()).unwrap_or(false) {
                std::os::windows::fs::symlink_dir(&target, dst)?;
            } else {
                std::os::windows::fs::symlink_file(&target, dst)?;
            }
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&target, dst)?;
        }
    } else if meta.is_dir() {
        std::fs::create_dir_all(dst)?;
        for entry in std::fs::read_dir(src)? {
            let entry = entry?;
            let child_dst = dst.join(entry.file_name());
            copy_path_recursive(&entry.path(), &child_dst)?;
        }
    } else {
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(src, dst)?;
    }
    Ok(())
}

fn move_path_sync(from: &Path, to: &Path) -> Result<()> {
    if to.symlink_metadata().is_ok() {
        return Err(anyhow!(
            "Target already exists when moving: {}",
            to.display()
        ));
    }
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    match std::fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {
            if let Err(copy_err) = copy_path_recursive(from, to) {
                let _ = remove_path_sync(to);
                return Err(copy_err);
            }
            remove_path_sync(from)?;
            Ok(())
        }
        Err(e) => Err(e.into()),
    }
}

/// Reversible batch rename action storing `(old_path, new_path)` pairs.
pub struct BulkRenameAction {
    pub renames: Vec<(FilesPath, FilesPath)>,
}

impl UndoableAction for BulkRenameAction {
    fn execute(&self) -> Result<()> {
        let mut applied: Vec<usize> = Vec::with_capacity(self.renames.len());
        for (idx, (old_path, new_path)) in self.renames.iter().enumerate() {
            if let Err(e) = std::fs::rename(old_path.as_path(), new_path.as_path()) {
                for rev_idx in applied.into_iter().rev() {
                    let (prev_old, prev_new) = &self.renames[rev_idx];
                    let _ = std::fs::rename(prev_new.as_path(), prev_old.as_path());
                }
                return Err(e.into());
            }
            applied.push(idx);
        }
        Ok(())
    }

    fn undo(&self) -> Result<()> {
        let mut reverted: Vec<usize> = Vec::with_capacity(self.renames.len());
        for (idx, (old_path, new_path)) in self.renames.iter().enumerate().rev() {
            if let Err(e) = std::fs::rename(new_path.as_path(), old_path.as_path()) {
                for fwd_idx in reverted.into_iter().rev() {
                    let (orig_old, orig_new) = &self.renames[fwd_idx];
                    let _ = std::fs::rename(orig_old.as_path(), orig_new.as_path());
                }
                return Err(e.into());
            }
            reverted.push(idx);
        }
        Ok(())
    }

    fn name(&self) -> &str {
        "Bulk Rename"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestDir(PathBuf);
    impl TestDir {
        fn new(label: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("files_rs_{}_{}", label, uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }
    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn test_undo_redo_copy_files_action() {
        let tmp = TestDir::new("undo_copy");
        let src = tmp.0.join("src_folder");
        std::fs::create_dir_all(src.join("nested")).unwrap();
        std::fs::write(src.join("nested/hello.txt"), b"world").unwrap();
        let dst = tmp.0.join("copied_folder");
        copy_path_recursive(&src, &dst).unwrap();

        let mut mgr = UndoRedoManager::new();
        mgr.record_executed(Box::new(CopyFilesAction {
            pairs: vec![(src.clone(), dst.clone())],
        }));

        assert!(dst.join("nested/hello.txt").exists());
        mgr.undo().unwrap();
        assert!(!dst.exists(), "undo Copy should remove copied destination");
        assert!(src.join("nested/hello.txt").exists(), "source remains intact");

        mgr.redo().unwrap();
        assert_eq!(
            std::fs::read(dst.join("nested/hello.txt")).unwrap(),
            b"world"
        );
    }

    #[test]
    fn test_undo_redo_move_files_action() {
        let tmp = TestDir::new("undo_move");
        let src = tmp.0.join("note.txt");
        let dst = tmp.0.join("sub/note.txt");
        std::fs::write(&src, b"payload").unwrap();
        move_path_sync(&src, &dst).unwrap();

        let mut mgr = UndoRedoManager::new();
        mgr.record_executed(Box::new(MoveFilesAction {
            pairs: vec![(src.clone(), dst.clone())],
        }));

        assert!(!src.exists() && dst.exists());
        mgr.undo().unwrap();
        assert!(src.exists() && !dst.exists());

        mgr.redo().unwrap();
        assert!(!src.exists() && dst.exists());
        assert_eq!(std::fs::read(&dst).unwrap(), b"payload");
    }

    #[test]
    fn test_undo_redo_create_item_action() {
        let tmp = TestDir::new("undo_create");
        let file_p = tmp.0.join("created.txt");
        let mut mgr = UndoRedoManager::new();
        mgr.perform(Box::new(CreateItemAction {
            path: FilesPath::from(file_p.clone()),
            is_folder: false,
        }))
        .unwrap();
        assert!(file_p.exists());
        mgr.undo().unwrap();
        assert!(!file_p.exists());
        mgr.redo().unwrap();
        assert!(file_p.exists());
    }

    #[test]
    fn test_bulk_rename_action_undo_redo() {
        let tmp = TestDir::new("undo_bulk_rename");
        let a_old = tmp.0.join("report_2025_1.txt");
        let a_new = tmp.0.join("report_2026_1.txt");
        let b_old = tmp.0.join("report_2025_2.txt");
        let b_new = tmp.0.join("report_2026_2.txt");
        std::fs::write(&a_old, b"one").unwrap();
        std::fs::write(&b_old, b"two").unwrap();

        let mut mgr = UndoRedoManager::new();
        mgr.perform(Box::new(BulkRenameAction {
            renames: vec![
                (FilesPath::from(a_old.clone()), FilesPath::from(a_new.clone())),
                (FilesPath::from(b_old.clone()), FilesPath::from(b_new.clone())),
            ],
        }))
        .unwrap();
        assert!(a_new.exists() && b_new.exists());
        assert!(!a_old.exists() && !b_old.exists());

        mgr.undo().unwrap();
        assert!(a_old.exists() && b_old.exists());
        assert!(!a_new.exists() && !b_new.exists());

        mgr.redo().unwrap();
        assert!(a_new.exists() && b_new.exists());
    }
}
