use crate::path_util::FilesPath;
use anyhow::Result;
use git2::{Repository, StatusOptions};

#[derive(Debug, Clone, PartialEq)]
pub struct GitProperties {
    pub branch: String,
    pub status: String,
    pub last_commit: String,
}

/// Git status of a single file
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitFileStatus {
    /// File is unmodified
    Clean,
    /// File has been modified
    Modified,
    /// File has been added to staging
    Added,
    /// File has been deleted
    Deleted,
    /// File is untracked
    Untracked,
    /// File has been renamed
    Renamed,
    /// File has been copied
    Copied,
    /// File has been staged (in index, awaiting commit)
    Staged,
    /// File has merge conflicts
    Conflicted,
    /// File has been ignored
    Ignored,
    /// Unknown status
    Unknown,
}

impl GitFileStatus {
    /// Get a short label/icon representation
    pub fn label(&self) -> &'static str {
        match self {
            GitFileStatus::Clean => "✓",
            GitFileStatus::Modified => "✎",
            GitFileStatus::Added => "+",
            GitFileStatus::Deleted => "✕",
            GitFileStatus::Untracked => "?",
            GitFileStatus::Renamed => "→",
            GitFileStatus::Copied => "⊕",
            GitFileStatus::Staged => "●",
            GitFileStatus::Conflicted => "⚠",
            GitFileStatus::Ignored => "!",
            GitFileStatus::Unknown => "·",
        }
    }

    /// Get a human-readable description
    pub fn description(&self) -> &'static str {
        match self {
            GitFileStatus::Clean => "Clean",
            GitFileStatus::Modified => "Modified",
            GitFileStatus::Added => "Added",
            GitFileStatus::Deleted => "Deleted",
            GitFileStatus::Untracked => "Untracked",
            GitFileStatus::Renamed => "Renamed",
            GitFileStatus::Copied => "Copied",
            GitFileStatus::Staged => "Staged",
            GitFileStatus::Conflicted => "Conflicted",
            GitFileStatus::Ignored => "Ignored",
            GitFileStatus::Unknown => "Unknown",
        }
    }
}

/// Information about the last commit for a file
#[derive(Debug, Clone, PartialEq)]
pub struct GitCommitInfo {
    pub author: String,
    pub message: String,
    pub date: String,
}

/// Changed file entry for the interactive Git popover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitChangedFile {
    pub path: String,
    pub staged: bool,
    pub status: GitFileStatus,
}

/// Compact commit summary for the interactive Git history tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitCommitSummary {
    pub short_oid: String,
    pub summary: String,
    pub author: String,
    pub time_secs: i64,
}

pub struct GitService;

impl GitService {
    pub fn get_properties(path: &FilesPath) -> Result<Option<GitProperties>> {
        let repo = Repository::discover(path.as_path())?;
        let head = repo.head()?;
        let branch = head.shorthand().unwrap_or("unknown").to_string();

        let mut status_options = StatusOptions::new();
        status_options.include_untracked(true);
        let statuses = repo.statuses(Some(&mut status_options))?;
        let status_summary = if statuses.is_empty() {
            "Clean".to_string()
        } else {
            format!("{} changes", statuses.len())
        };

        let commit = repo.head()?.peel_to_commit()?;
        let last_commit = format!(
            "{} - {}",
            commit.id().to_string().get(0..7).unwrap_or(""),
            commit.summary().ok().flatten().unwrap_or("No summary")
        );

        Ok(Some(GitProperties {
            branch,
            status: status_summary,
            last_commit,
        }))
    }

    /// Returns `(ahead, behind)` relative to the current branch's upstream, if configured.
    pub fn get_ahead_behind(path: &FilesPath) -> Option<(usize, usize)> {
        let repo = Repository::discover(path.as_path()).ok()?;
        let head = repo.head().ok()?;
        if !head.is_branch() {
            return None;
        }
        let local_oid = head.target()?;
        let branch = git2::Branch::wrap(head);
        let upstream = branch.upstream().ok()?;
        let upstream_oid = upstream.get().target()?;
        repo.graph_ahead_behind(local_oid, upstream_oid).ok()
    }

    /// List local branches as `(name, is_head)` sorted alphabetically (HEAD first or flagged).
    pub fn list_local_branches(path: &FilesPath) -> Vec<(String, bool)> {
        let Ok(repo) = Repository::discover(path.as_path()) else {
            return Vec::new();
        };
        let Ok(branches) = repo.branches(Some(git2::BranchType::Local)) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (b, _) in branches.flatten() {
            if let Ok(name) = b.name() {
                out.push((name.to_string(), b.is_head()));
            }
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    /// Safely check out an existing local branch by name.
    pub fn checkout_branch(path: &FilesPath, branch_name: &str) -> Result<()> {
        let repo = Repository::discover(path.as_path())?;
        let refname = format!("refs/heads/{branch_name}");
        repo.set_head(&refname)?;
        let mut opts = git2::build::CheckoutBuilder::new();
        opts.safe();
        repo.checkout_head(Some(&mut opts))?;
        Ok(())
    }

    /// Return all staged and unstaged changed files in a single `repo.statuses` pass.
    pub fn get_changed_files(path: &FilesPath) -> Vec<GitChangedFile> {
        let Ok(repo) = Repository::discover(path.as_path()) else {
            return Vec::new();
        };
        let mut opts = StatusOptions::new();
        opts.include_untracked(true)
            .recurse_untracked_dirs(true)
            .renames_head_to_index(true);
        let Ok(statuses) = repo.statuses(Some(&mut opts)) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for entry in statuses.iter() {
            let Ok(rel) = entry.path() else {
                continue;
            };
            let st = entry.status();
            let staged_status = if st.contains(git2::Status::INDEX_NEW) {
                Some(GitFileStatus::Added)
            } else if st.contains(git2::Status::INDEX_MODIFIED) {
                Some(GitFileStatus::Modified)
            } else if st.contains(git2::Status::INDEX_DELETED) {
                Some(GitFileStatus::Deleted)
            } else if st.contains(git2::Status::INDEX_RENAMED) {
                Some(GitFileStatus::Renamed)
            } else {
                None
            };
            if let Some(status) = staged_status {
                out.push(GitChangedFile {
                    path: rel.to_string(),
                    staged: true,
                    status,
                });
            }
            let wt_status = if st.contains(git2::Status::WT_NEW) {
                Some(GitFileStatus::Untracked)
            } else if st.contains(git2::Status::WT_MODIFIED) {
                Some(GitFileStatus::Modified)
            } else if st.contains(git2::Status::WT_DELETED) {
                Some(GitFileStatus::Deleted)
            } else if st.contains(git2::Status::WT_RENAMED) {
                Some(GitFileStatus::Renamed)
            } else {
                None
            };
            if let Some(status) = wt_status {
                out.push(GitChangedFile {
                    path: rel.to_string(),
                    staged: false,
                    status,
                });
            }
        }
        out
    }

    /// Stage a single repository-relative path (or remove it if deleted from the working tree).
    pub fn stage_file(path: &FilesPath, rel_path: &str) -> Result<()> {
        let repo = Repository::discover(path.as_path())?;
        let workdir = repo
            .workdir()
            .ok_or_else(|| anyhow::anyhow!("bare repository has no working tree"))?;
        let mut index = repo.index()?;
        let abs = workdir.join(rel_path);
        if abs.exists() {
            index.add_path(std::path::Path::new(rel_path))?;
        } else {
            index.remove_path(std::path::Path::new(rel_path))?;
        }
        index.write()?;
        Ok(())
    }

    /// Unstage a single repository-relative path back to `HEAD` (or remove on unborn branch).
    pub fn unstage_file(path: &FilesPath, rel_path: &str) -> Result<()> {
        let repo = Repository::discover(path.as_path())?;
        if let Ok(head_obj) = repo.head().and_then(|h| h.peel(git2::ObjectType::Commit)) {
            repo.reset_default(Some(&head_obj), [rel_path])?;
        } else {
            let mut index = repo.index()?;
            index.remove_path(std::path::Path::new(rel_path))?;
            index.write()?;
        }
        Ok(())
    }

    /// Stage all working-tree changes (`git add -A`).
    pub fn stage_all(path: &FilesPath) -> Result<()> {
        let repo = Repository::discover(path.as_path())?;
        let mut index = repo.index()?;
        index.add_all(["*"], git2::IndexAddOption::DEFAULT, None)?;
        index.write()?;
        Ok(())
    }

    /// Commit currently staged changes and return the 7-character short commit OID.
    pub fn commit_staged(path: &FilesPath, message: &str) -> Result<String> {
        let msg = message.trim();
        if msg.is_empty() {
            anyhow::bail!("Commit message cannot be empty");
        }
        let repo = Repository::discover(path.as_path())?;
        let mut index = repo.index()?;
        let tree_oid = index.write_tree()?;
        let tree = repo.find_tree(tree_oid)?;
        let sig = repo
            .signature()
            .or_else(|_| git2::Signature::now("Files-Rust User", "user@localhost"))?;
        let parent_commit = repo.head().ok().and_then(|h| h.peel_to_commit().ok());
        let parents: Vec<&git2::Commit<'_>> = parent_commit.iter().collect();
        let oid = repo.commit(Some("HEAD"), &sig, &sig, msg, &tree, &parents)?;
        let oid_str = oid.to_string();
        Ok(oid_str.get(..7).unwrap_or(&oid_str).to_string())
    }

    /// Create a new local branch at `HEAD` and optionally check it out.
    pub fn create_branch(path: &FilesPath, branch_name: &str, checkout: bool) -> Result<()> {
        let name = branch_name.trim();
        if name.is_empty() || name.contains(char::is_whitespace) {
            anyhow::bail!("Invalid branch name: \"{name}\"");
        }
        let repo = Repository::discover(path.as_path())?;
        let commit = repo.head()?.peel_to_commit()?;
        repo.branch(name, &commit, false)?;
        drop(commit);
        drop(repo);
        if checkout {
            Self::checkout_branch(path, name)?;
        }
        Ok(())
    }

    /// Return up to `limit` recent commits reachable from `HEAD` sorted newest-first.
    pub fn recent_commits(path: &FilesPath, limit: usize) -> Vec<GitCommitSummary> {
        let Ok(repo) = Repository::discover(path.as_path()) else {
            return Vec::new();
        };
        let Ok(mut revwalk) = repo.revwalk() else {
            return Vec::new();
        };
        if revwalk.push_head().is_err() {
            return Vec::new();
        }
        let _ = revwalk.set_sorting(git2::Sort::TIME);
        let mut out = Vec::new();
        for oid in revwalk.take(limit).flatten() {
            if let Ok(commit) = repo.find_commit(oid) {
                let oid_str = oid.to_string();
                out.push(GitCommitSummary {
                    short_oid: oid_str.get(..7).unwrap_or(&oid_str).to_string(),
                    summary: commit
                        .summary()
                        .ok()
                        .flatten()
                        .unwrap_or("(no message)")
                        .to_string(),
                    author: commit.author().name().unwrap_or("Unknown").to_string(),
                    time_secs: commit.time().seconds(),
                });
            }
        }
        out
    }

    /// Check if a path is inside a git repository
    pub fn is_repo(path: &FilesPath) -> bool {
        Repository::discover(path.as_path()).is_ok()
    }

    /// Get the branch name for the repo containing this path
    pub fn get_branch(path: &FilesPath) -> Option<String> {
        let repo = Repository::discover(path.as_path()).ok()?;
        match repo.head() {
            Ok(head) => {
                if head.is_branch() {
                    head.shorthand().ok().map(|s| s.to_string())
                } else {
                    head.target()
                        .map(|oid| format!("HEAD ({:.7})", oid.to_string()))
                }
            }
            Err(e) if e.code() == git2::ErrorCode::UnbornBranch => repo
                .find_reference("HEAD")
                .ok()
                .and_then(|r| r.symbolic_target().ok().flatten().map(|s| s.to_string()))
                .map(|target| {
                    target
                        .strip_prefix("refs/heads/")
                        .unwrap_or(&target)
                        .to_string()
                }),
            Err(_) => None,
        }
    }

    fn join_normalized_path(workdir: &std::path::Path, rel: &str) -> FilesPath {
        let joined: std::path::PathBuf = workdir
            .components()
            .chain(std::path::Path::new(rel).components())
            .collect();
        FilesPath::new(joined)
    }

    /// Batch-compute git statuses for all non-clean files in the repository containing `dir_path`.
    /// Opens the repository once and runs a single status scan instead of per-file repo discovery.
    pub fn get_directory_statuses(
        dir_path: &FilesPath,
    ) -> std::collections::HashMap<FilesPath, GitFileStatus> {
        let mut map = std::collections::HashMap::new();
        let repo = match Repository::discover(dir_path.as_path()) {
            Ok(r) => r,
            Err(_) => return map,
        };
        if repo.is_bare() {
            return map;
        }
        let workdir = match repo.workdir() {
            Some(w) => w.to_path_buf(),
            None => return map,
        };
        let mut opts = StatusOptions::new();
        opts.include_untracked(true)
            .recurse_untracked_dirs(false)
            .include_ignored(false);
        if let Ok(statuses) = repo.statuses(Some(&mut opts)) {
            for entry in statuses.iter() {
                if let Ok(rel_path) = entry.path() {
                    let clean_rel = rel_path.trim_end_matches('/');
                    let st = entry.status();
                    use git2::Status;
                    let file_status = if st.contains(Status::CONFLICTED) {
                        GitFileStatus::Conflicted
                    } else if st == Status::CURRENT {
                        GitFileStatus::Clean
                    } else if st.contains(Status::WT_NEW) {
                        GitFileStatus::Untracked
                    } else if st.contains(Status::INDEX_NEW) {
                        GitFileStatus::Added
                    } else if st.contains(Status::WT_MODIFIED) {
                        GitFileStatus::Modified
                    } else if st.contains(Status::INDEX_MODIFIED) {
                        GitFileStatus::Staged
                    } else if st.contains(Status::WT_DELETED) || st.contains(Status::INDEX_DELETED)
                    {
                        GitFileStatus::Deleted
                    } else if st.contains(Status::WT_RENAMED) || st.contains(Status::INDEX_RENAMED)
                    {
                        GitFileStatus::Renamed
                    } else if st.contains(Status::IGNORED) {
                        GitFileStatus::Ignored
                    } else {
                        GitFileStatus::Modified
                    };
                    let full_path = Self::join_normalized_path(&workdir, clean_rel);
                    map.insert(full_path, file_status);
                }
            }
        }
        map
    }

    /// Get the git status of a specific file within a repository
    pub fn get_file_status(path: &FilesPath) -> GitFileStatus {
        let repo = match Repository::discover(path.as_path()) {
            Ok(r) => r,
            Err(_) => return GitFileStatus::Unknown,
        };

        // Get the relative path within the repo
        let repo_path = match repo.workdir() {
            Some(p) => p,
            None => return GitFileStatus::Unknown,
        };

        let relative = match path.as_path().strip_prefix(repo_path) {
            Ok(r) => r,
            Err(_) => return GitFileStatus::Unknown,
        };

        match repo.status_file(relative) {
            Ok(status) => {
                use git2::Status;
                if status == Status::CURRENT {
                    GitFileStatus::Clean
                } else if status.contains(Status::WT_NEW) || status.contains(Status::INDEX_NEW) {
                    GitFileStatus::Added
                } else if status.contains(Status::WT_MODIFIED)
                    || status.contains(Status::INDEX_MODIFIED)
                {
                    GitFileStatus::Modified
                } else if status.contains(Status::WT_DELETED)
                    || status.contains(Status::INDEX_DELETED)
                {
                    GitFileStatus::Deleted
                } else if status.contains(Status::WT_RENAMED)
                    || status.contains(Status::INDEX_RENAMED)
                {
                    GitFileStatus::Renamed
                } else if status.contains(Status::WT_TYPECHANGE)
                    || status.contains(Status::INDEX_TYPECHANGE)
                {
                    GitFileStatus::Modified
                } else if status.contains(Status::IGNORED) {
                    GitFileStatus::Ignored
                } else if status.contains(Status::CONFLICTED) {
                    GitFileStatus::Modified
                } else {
                    GitFileStatus::Unknown
                }
            }
            Err(_) => GitFileStatus::Unknown,
        }
    }

    /// Get the last commit information for a specific file.
    /// Walks the git log filtered by path to find the most recent commit that
    /// actually touched this file, rather than just returning HEAD.
    pub fn get_last_commit(path: &FilesPath) -> Option<GitCommitInfo> {
        let repo = Repository::discover(path.as_path()).ok()?;

        // Get the relative path within the repo (canonicalize both sides so Windows 8.3
        // short paths like RUNNER~1 match libgit2's resolved workdir path).
        let repo_workdir = repo.workdir()?;
        let canonical_path =
            dunce::canonicalize(path.as_path()).unwrap_or_else(|_| path.as_path().to_path_buf());
        let canonical_workdir =
            dunce::canonicalize(repo_workdir).unwrap_or_else(|_| repo_workdir.to_path_buf());
        let relative_path = canonical_path.strip_prefix(&canonical_workdir).ok()?;

        // Walk the log filtered to the specific file
        let mut revwalk = repo.revwalk().ok()?;
        revwalk.set_sorting(git2::Sort::TIME).ok()?;
        revwalk.push_head().ok()?;

        for oid_result in revwalk {
            let oid = oid_result.ok()?;
            let commit = repo.find_commit(oid).ok()?;

            // Check if this commit touches our file
            let commit_tree = commit.tree().ok()?;
            let parent_tree = commit.parent(0).ok().and_then(|p| p.tree().ok());

            let mut diff_opts = git2::DiffOptions::new();
            diff_opts.pathspec(relative_path).ok()?;

            let diff = repo
                .diff_tree_to_tree(
                    parent_tree.as_ref(),
                    Some(&commit_tree),
                    Some(&mut diff_opts),
                )
                .ok()?;

            if diff.deltas().len() > 0 {
                // This commit touched our file
                let author = commit.author().name().unwrap_or("Unknown").to_string();
                let message = commit.summary().ok().flatten().unwrap_or("No message").to_string();
                let time = commit.time();
                let seconds = time.seconds();
                let datetime = if seconds >= 0 {
                    use std::time::UNIX_EPOCH;
                    if let Some(d) =
                        UNIX_EPOCH.checked_add(std::time::Duration::from_secs(seconds as u64))
                    {
                        format_timestamp(d)
                    } else {
                        "Unknown date".to_string()
                    }
                } else {
                    "Unknown date".to_string()
                };

                return Some(GitCommitInfo {
                    author,
                    message,
                    date: datetime,
                });
            }
        }

        // Fallback: if no commit found via revwalk (e.g., initial commit), try HEAD
        let head = repo.head().ok()?;
        let commit = head.peel_to_commit().ok()?;
        let author = commit.author().name().unwrap_or("Unknown").to_string();
        let message = commit.summary().ok().flatten().unwrap_or("No message").to_string();
        let time = commit.time();
        let seconds = time.seconds();
        let datetime = if seconds >= 0 {
            use std::time::UNIX_EPOCH;
            UNIX_EPOCH
                .checked_add(std::time::Duration::from_secs(seconds as u64))
                .map(format_timestamp)
                .unwrap_or_else(|| "Unknown date".to_string())
        } else {
            "Unknown date".to_string()
        };

        Some(GitCommitInfo {
            author,
            message,
            date: datetime,
        })
    }
}

/// Format a SystemTime as YYYY-MM-DD HH:MM:SS using only std library
fn format_timestamp(t: std::time::SystemTime) -> String {
    use std::time::UNIX_EPOCH;
    let duration = t.duration_since(UNIX_EPOCH).unwrap_or_default();
    let total_secs = duration.as_secs();

    // Simple leap-year-aware date calculation
    let days = total_secs / 86400;
    let time_secs = total_secs % 86400;
    let hours = time_secs / 3600;
    let minutes = (time_secs % 3600) / 60;
    let seconds = time_secs % 60;

    // Calculate year, month, day from days since epoch (1970-01-01)
    let mut y = 1970i64;
    let mut remaining = days as i64;
    loop {
        let days_in_year = if is_leap(y) { 366 } else { 365 };
        if remaining < days_in_year {
            break;
        }
        remaining -= days_in_year;
        y += 1;
    }

    let month_days = if is_leap(y) {
        [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
    } else {
        [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
    };

    let mut m = 0usize;
    for (i, &md) in month_days.iter().enumerate() {
        if remaining < md as i64 {
            m = i;
            break;
        }
        remaining -= md as i64;
    }

    let day = remaining + 1; // days are 1-indexed

    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        y,
        m + 1,
        day,
        hours,
        minutes,
        seconds
    )
}

fn is_leap(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_git_properties_creation() {
        let props = GitProperties {
            branch: "main".to_string(),
            status: "Clean".to_string(),
            last_commit: "abc1234 - Initial commit".to_string(),
        };

        assert_eq!(props.branch, "main");
        assert_eq!(props.status, "Clean");
        assert!(props.last_commit.contains("abc1234"));
    }

    #[test]
    fn test_git_properties_with_changes() {
        let props = GitProperties {
            branch: "feature/test".to_string(),
            status: "5 changes".to_string(),
            last_commit: "def5678 - Add new feature".to_string(),
        };

        assert_eq!(props.branch, "feature/test");
        assert_eq!(props.status, "5 changes");
        assert!(props.last_commit.contains("def5678"));
    }

    #[test]
    fn test_get_properties_nonexistent_path() {
        // Test that get_properties returns an error for a path that doesn't exist
        // or is not in a git repository
        let temp_dir = tempfile::TempDir::new().unwrap();
        let non_git_path = FilesPath::from(temp_dir.path().to_str().unwrap());

        // Should fail because the temp dir is not a git repository
        let result = GitService::get_properties(&non_git_path);
        assert!(result.is_err());
    }

    #[test]
    fn test_git_properties_debug() {
        let props = GitProperties {
            branch: "develop".to_string(),
            status: "2 changes".to_string(),
            last_commit: "1234567 - Bug fix".to_string(),
        };

        let debug_str = format!("{:?}", props);
        assert!(debug_str.contains("develop"));
        assert!(debug_str.contains("2 changes"));
    }

    #[test]
    fn test_git_properties_clone() {
        let props1 = GitProperties {
            branch: "main".to_string(),
            status: "Clean".to_string(),
            last_commit: "abc123 - test".to_string(),
        };

        let props2 = props1.clone();
        assert_eq!(props1.branch, props2.branch);
        assert_eq!(props1.status, props2.status);
        assert_eq!(props1.last_commit, props2.last_commit);
    }

    #[test]
    fn test_git_properties_partial_eq() {
        let props1 = GitProperties {
            branch: "main".to_string(),
            status: "Clean".to_string(),
            last_commit: "abc123 - test".to_string(),
        };

        let props2 = GitProperties {
            branch: "main".to_string(),
            status: "Clean".to_string(),
            last_commit: "abc123 - test".to_string(),
        };

        let props3 = GitProperties {
            branch: "feature".to_string(),
            status: "Clean".to_string(),
            last_commit: "abc123 - test".to_string(),
        };

        assert_eq!(props1, props2);
        assert_ne!(props1, props3);
    }

    #[test]
    fn test_git_file_status_label() {
        // Verify each variant returns the correct icon
        assert_eq!(GitFileStatus::Clean.label(), "✓");
        assert_eq!(GitFileStatus::Modified.label(), "✎");
        assert_eq!(GitFileStatus::Added.label(), "+");
        assert_eq!(GitFileStatus::Deleted.label(), "✕");
        assert_eq!(GitFileStatus::Untracked.label(), "?");
        assert_eq!(GitFileStatus::Renamed.label(), "→");
        assert_eq!(GitFileStatus::Copied.label(), "⊕");
        assert_eq!(GitFileStatus::Ignored.label(), "!");
        assert_eq!(GitFileStatus::Unknown.label(), "·");
    }

    #[test]
    fn test_git_service_get_branch_on_real_repo() {
        // Create a temp directory and init a git repo
        let temp_dir = TempDir::new().unwrap();
        let repo_path = temp_dir.path();

        // Initialize a git repository
        let repo = git2::Repository::init(repo_path).unwrap();

        // Create an initial commit so we have a HEAD with a branch
        let sig = git2::Signature::now("Test", "test@test.com").unwrap();
        let tree_id = {
            let mut index = repo.index().unwrap();
            let oid = index.write_tree().unwrap();
            repo.find_tree(oid).unwrap().id()
        };
        let tree = repo.find_tree(tree_id).unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "Initial commit", &tree, &[])
            .unwrap();

        // Now test get_branch
        let files_path = FilesPath::from(repo_path.to_str().unwrap());
        let branch = GitService::get_branch(&files_path);
        assert!(branch.is_some());
        let branch_name = branch.unwrap();
        assert!(
            branch_name == "master" || branch_name == "main",
            "unexpected default branch: {}",
            branch_name
        );
    }

    #[test]
    fn test_get_last_commit_for_file() {
        // Create a temp directory and init a git repo
        let temp_dir = TempDir::new().unwrap();
        let repo_path = temp_dir.path();

        // Initialize a git repository
        let repo = git2::Repository::init(repo_path).unwrap();

        // Create a file and add it to the index
        let file_path = repo_path.join("test.txt");
        std::fs::write(&file_path, b"Hello, world!").unwrap();

        // Stage the file
        let mut index = repo.index().unwrap();
        index.add_path(std::path::Path::new("test.txt")).unwrap();
        index.write().unwrap();

        // Get the tree
        let tree_id = index.write_tree().unwrap();
        let tree = repo.find_tree(tree_id).unwrap();

        // Commit
        let sig = git2::Signature::now("Test Author", "test@test.com").unwrap();
        repo.commit(
            Some("HEAD"),
            &sig,
            &sig,
            "My test commit message",
            &tree,
            &[],
        )
        .unwrap();

        // Now test get_last_commit for the file
        let files_path = FilesPath::from(file_path.to_str().unwrap());
        let commit_info = GitService::get_last_commit(&files_path);

        assert!(commit_info.is_some());
        let info = commit_info.unwrap();
        assert_eq!(info.author, "Test Author");
        assert!(info.message.contains("My test commit message"));
        assert!(!info.date.is_empty());
    }

    #[test]
    fn test_get_directory_statuses_batch() {
        let temp_dir = TempDir::new().unwrap();
        let repo_path = temp_dir.path();
        let _repo = git2::Repository::init(repo_path).unwrap();

        let untracked_file = repo_path.join("untracked.rs");
        std::fs::write(&untracked_file, b"fn main() {}").unwrap();

        let dir_files_path = FilesPath::new(repo_path);
        let statuses = GitService::get_directory_statuses(&dir_files_path);
        assert!(
            statuses.values().any(|s| *s == GitFileStatus::Added || *s == GitFileStatus::Untracked),
            "Batch directory status scan should detect newly created file in a single pass"
        );
    }

    #[test]
    fn test_list_local_branches_and_checkout() {
        let temp_dir = TempDir::new().unwrap();
        let repo_path = temp_dir.path();
        let repo = git2::Repository::init(repo_path).unwrap();

        std::fs::write(repo_path.join("a.txt"), b"hi").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(std::path::Path::new("a.txt")).unwrap();
        index.write().unwrap();
        let tree_id = index.write_tree().unwrap();
        let tree = repo.find_tree(tree_id).unwrap();
        let sig = git2::Signature::now("Test", "t@example.com").unwrap();
        let oid = repo
            .commit(Some("HEAD"), &sig, &sig, "init", &tree, &[])
            .unwrap();
        let commit = repo.find_commit(oid).unwrap();
        repo.branch("feature/test", &commit, false).unwrap();

        let dir_files_path = FilesPath::new(repo_path);
        let branches = GitService::list_local_branches(&dir_files_path);
        assert!(branches.iter().any(|(n, _)| n == "feature/test"));

        GitService::checkout_branch(&dir_files_path, "feature/test").unwrap();
        assert_eq!(
            GitService::get_branch(&dir_files_path).as_deref(),
            Some("feature/test")
        );
        assert_eq!(GitService::get_ahead_behind(&dir_files_path), None);
    }

    #[test]
    fn test_git_stage_unstage_commit_branch_and_history() {
        let temp_dir = TempDir::new().unwrap();
        let repo_path = temp_dir.path();
        let _repo = git2::Repository::init(repo_path).unwrap();
        let dir_fp = FilesPath::new(repo_path);

        std::fs::write(repo_path.join("hello.txt"), b"hello").unwrap();
        let changes = GitService::get_changed_files(&dir_fp);
        assert!(changes.iter().any(|c| c.path == "hello.txt" && !c.staged));

        GitService::stage_file(&dir_fp, "hello.txt").unwrap();
        assert!(GitService::get_changed_files(&dir_fp)
            .iter()
            .any(|c| c.path == "hello.txt" && c.staged));

        GitService::unstage_file(&dir_fp, "hello.txt").unwrap();
        assert!(GitService::get_changed_files(&dir_fp)
            .iter()
            .any(|c| c.path == "hello.txt" && !c.staged));

        GitService::stage_all(&dir_fp).unwrap();
        let short_oid = GitService::commit_staged(&dir_fp, "initial commit").unwrap();
        assert_eq!(short_oid.len(), 7);
        assert!(GitService::get_changed_files(&dir_fp).is_empty());

        GitService::create_branch(&dir_fp, "feat/ui", true).unwrap();
        assert_eq!(GitService::get_branch(&dir_fp).as_deref(), Some("feat/ui"));

        let history = GitService::recent_commits(&dir_fp, 10);
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].summary, "initial commit");
    }
}
