//! `fselect`-style metadata query predicate parser for Omnibar search.
//!
//! Parses structured tokens alongside free-text terms:
//! - `ext:pdf` / `ext:png,jpg`
//! - `size:>10MB`, `size:<500KB`, `size:>=1GB`
//! - `modified:today`, `modified:7d`, `modified:24h`
//! - `type:dir` / `type:file`
//! - `tag:work`

use crate::domain::metadata::FileItem;
use crate::storage::storage::FileType;
use std::time::{Duration, SystemTime};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizeOp {
    Gt,
    Gte,
    Lt,
    Lte,
    Eq,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Predicate {
    Ext(Vec<String>),
    Size(SizeOp, u64),
    ModifiedWithin(Duration),
    TypeDir(bool),
    Tag(String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MetadataQuery {
    pub predicates: Vec<Predicate>,
    pub text_terms: Vec<String>,
}

fn parse_size_bytes(raw: &str) -> Option<u64> {
    let s = raw.trim().to_ascii_lowercase();
    let split = s
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(s.len());
    let num: f64 = s[..split].parse().ok()?;
    let unit = s[split..].trim();
    let mult: f64 = match unit {
        "" | "b" => 1.0,
        "k" | "kb" | "kib" => 1024.0,
        "m" | "mb" | "mib" => 1024.0 * 1024.0,
        "g" | "gb" | "gib" => 1024.0 * 1024.0 * 1024.0,
        "t" | "tb" | "tib" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some((num * mult).max(0.0) as u64)
}

fn parse_duration_token(raw: &str) -> Option<Duration> {
    let s = raw.trim().to_ascii_lowercase();
    if s == "today" {
        return Some(Duration::from_secs(24 * 3600));
    }
    if s == "week" {
        return Some(Duration::from_secs(7 * 24 * 3600));
    }
    if s == "month" {
        return Some(Duration::from_secs(30 * 24 * 3600));
    }
    let split = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    let n: u64 = s[..split].parse().ok()?;
    match s[split..].trim() {
        "m" | "min" => Some(Duration::from_secs(n * 60)),
        "h" | "hr" => Some(Duration::from_secs(n * 3600)),
        "d" | "day" | "days" => Some(Duration::from_secs(n * 24 * 3600)),
        "w" | "wk" => Some(Duration::from_secs(n * 7 * 24 * 3600)),
        _ => None,
    }
}

impl MetadataQuery {
    pub fn parse(input: &str) -> Self {
        let mut predicates = Vec::new();
        let mut text_terms = Vec::new();

        for tok in input.split_whitespace() {
            if let Some((k, v)) = tok.split_once(':') {
                let key = k.to_ascii_lowercase();
                match key.as_str() {
                    "ext" if !v.is_empty() => {
                        let exts = v
                            .split(',')
                            .map(|e| e.trim().trim_start_matches('.').to_ascii_lowercase())
                            .filter(|e| !e.is_empty())
                            .collect();
                        predicates.push(Predicate::Ext(exts));
                        continue;
                    }
                    "size" if !v.is_empty() => {
                        let (op, rest) = if let Some(r) = v.strip_prefix(">=") {
                            (SizeOp::Gte, r)
                        } else if let Some(r) = v.strip_prefix("<=") {
                            (SizeOp::Lte, r)
                        } else if let Some(r) = v.strip_prefix('>') {
                            (SizeOp::Gt, r)
                        } else if let Some(r) = v.strip_prefix('<') {
                            (SizeOp::Lt, r)
                        } else if let Some(r) = v.strip_prefix('=') {
                            (SizeOp::Eq, r)
                        } else {
                            (SizeOp::Gte, v)
                        };
                        if let Some(bytes) = parse_size_bytes(rest) {
                            predicates.push(Predicate::Size(op, bytes));
                            continue;
                        }
                    }
                    "modified" | "mod" | "date" if !v.is_empty() => {
                        if let Some(dur) = parse_duration_token(v) {
                            predicates.push(Predicate::ModifiedWithin(dur));
                            continue;
                        }
                    }
                    "type" if !v.is_empty() => match v.to_ascii_lowercase().as_str() {
                        "dir" | "folder" | "d" => {
                            predicates.push(Predicate::TypeDir(true));
                            continue;
                        }
                        "file" | "f" => {
                            predicates.push(Predicate::TypeDir(false));
                            continue;
                        }
                        _ => {}
                    },
                    "tag" if !v.is_empty() => {
                        predicates.push(Predicate::Tag(v.to_ascii_lowercase()));
                        continue;
                    }
                    _ => {}
                }
            }
            text_terms.push(tok.to_ascii_lowercase());
        }

        Self {
            predicates,
            text_terms,
        }
    }

    pub fn has_predicates(&self) -> bool {
        !self.predicates.is_empty()
    }

    /// Zero-I/O predicate evaluation against an already-loaded `FileItem`.
    pub fn matches(&self, item: &FileItem, item_tags: &[String]) -> bool {
        let name_lower = item.name.to_ascii_lowercase();
        for term in &self.text_terms {
            if !name_lower.contains(term) {
                return false;
            }
        }
        let is_dir = matches!(item.file_type, FileType::Directory);
        let now = SystemTime::now();
        for pred in &self.predicates {
            match pred {
                Predicate::Ext(exts) => {
                    if is_dir {
                        return false;
                    }
                    let ext = item
                        .path
                        .as_path()
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|s| s.to_ascii_lowercase())
                        .unwrap_or_default();
                    if !exts.contains(&ext) {
                        return false;
                    }
                }
                Predicate::Size(op, target) => {
                    let ok = match op {
                        SizeOp::Gt => item.size > *target,
                        SizeOp::Gte => item.size >= *target,
                        SizeOp::Lt => item.size < *target,
                        SizeOp::Lte => item.size <= *target,
                        SizeOp::Eq => item.size == *target,
                    };
                    if !ok {
                        return false;
                    }
                }
                Predicate::ModifiedWithin(dur) => {
                    let Some(m) = item.modified else {
                        return false;
                    };
                    let age = now.duration_since(m).unwrap_or(Duration::ZERO);
                    if age > *dur {
                        return false;
                    }
                }
                Predicate::TypeDir(want_dir) => {
                    if is_dir != *want_dir {
                        return false;
                    }
                }
                Predicate::Tag(want_tag) => {
                    if !item_tags
                        .iter()
                        .any(|t| t.to_ascii_lowercase().contains(want_tag))
                    {
                        return false;
                    }
                }
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::path_util::FilesPath;

    fn mk_item(name: &str, size: u64, is_dir: bool) -> FileItem {
        FileItem {
            name: name.to_string(),
            path: FilesPath::new(name),
            file_type: if is_dir {
                FileType::Directory
            } else {
                FileType::File
            },
            size,
            modified: Some(SystemTime::now()),
            created: None,
            is_hidden: false,
            is_system: false,
            tags: Vec::new(),
            cloud_status: Default::default(),
        }
    }

    #[test]
    fn test_metadata_query_parsing_and_matching() {
        let q = MetadataQuery::parse("ext:pdf,docx size:>1MB type:file tag:work report");
        assert!(q.has_predicates());
        let good = mk_item("Q4_report.pdf", 2 * 1024 * 1024, false);
        assert!(q.matches(&good, &["Work".to_string()]));
        let small = mk_item("Q4_report.pdf", 100 * 1024, false);
        assert!(!q.matches(&small, &["Work".to_string()]));
        let wrong_ext = mk_item("Q4_report.txt", 2 * 1024 * 1024, false);
        assert!(!q.matches(&wrong_ext, &["Work".to_string()]));
    }
}
