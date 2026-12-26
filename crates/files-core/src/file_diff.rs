//! Side-by-side 2-file text diff engine for Peek / Preview comparisons.

use std::io::Read;
use std::path::Path;

const MAX_DIFF_LINES: usize = 4_000;
const MAX_LCS_WINDOW: usize = 1_500;
const MAX_DIFF_BYTES: u64 = 256 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffKind {
    Equal,
    Added,
    Removed,
    Modified,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffRow {
    pub left_line: Option<usize>,
    pub right_line: Option<usize>,
    pub left_text: String,
    pub right_text: String,
    pub kind: DiffKind,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DiffResult {
    pub rows: Vec<DiffRow>,
    pub added: usize,
    pub removed: usize,
    pub modified: usize,
    pub equal: usize,
    pub truncated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RawOp {
    Equal(usize, usize),
    Remove(usize),
    Add(usize),
}

pub fn diff_lines(left: &str, right: &str) -> DiffResult {
    let mut left_lines: Vec<&str> = left.lines().collect();
    let mut right_lines: Vec<&str> = right.lines().collect();
    let mut truncated = false;
    if left_lines.len() > MAX_DIFF_LINES {
        left_lines.truncate(MAX_DIFF_LINES);
        truncated = true;
    }
    if right_lines.len() > MAX_DIFF_LINES {
        right_lines.truncate(MAX_DIFF_LINES);
        truncated = true;
    }

    let mut prefix = 0usize;
    while prefix < left_lines.len()
        && prefix < right_lines.len()
        && left_lines[prefix] == right_lines[prefix]
    {
        prefix += 1;
    }

    let mut suffix = 0usize;
    while suffix + prefix < left_lines.len()
        && suffix + prefix < right_lines.len()
        && left_lines[left_lines.len() - 1 - suffix]
            == right_lines[right_lines.len() - 1 - suffix]
    {
        suffix += 1;
    }

    let l_mid_end = left_lines.len() - suffix;
    let r_mid_end = right_lines.len() - suffix;
    let mut ops: Vec<RawOp> = Vec::with_capacity(left_lines.len().max(right_lines.len()));

    for i in 0..prefix {
        ops.push(RawOp::Equal(i, i));
    }

    let lm = &left_lines[prefix..l_mid_end];
    let rm = &right_lines[prefix..r_mid_end];
    if lm.len() <= MAX_LCS_WINDOW && rm.len() <= MAX_LCS_WINDOW {
        let rows = lm.len();
        let cols = rm.len();
        let mut dp = vec![0u32; (rows + 1) * (cols + 1)];
        let stride = cols + 1;
        for i in (0..rows).rev() {
            for j in (0..cols).rev() {
                dp[i * stride + j] = if lm[i] == rm[j] {
                    dp[(i + 1) * stride + (j + 1)] + 1
                } else {
                    dp[(i + 1) * stride + j].max(dp[i * stride + (j + 1)])
                };
            }
        }
        let (mut i, mut j) = (0usize, 0usize);
        while i < rows && j < cols {
            if lm[i] == rm[j] {
                ops.push(RawOp::Equal(prefix + i, prefix + j));
                i += 1;
                j += 1;
            } else if dp[(i + 1) * stride + j] >= dp[i * stride + (j + 1)] {
                ops.push(RawOp::Remove(prefix + i));
                i += 1;
            } else {
                ops.push(RawOp::Add(prefix + j));
                j += 1;
            }
        }
        while i < rows {
            ops.push(RawOp::Remove(prefix + i));
            i += 1;
        }
        while j < cols {
            ops.push(RawOp::Add(prefix + j));
            j += 1;
        }
    } else {
        truncated = true;
        for i in 0..lm.len() {
            ops.push(RawOp::Remove(prefix + i));
        }
        for j in 0..rm.len() {
            ops.push(RawOp::Add(prefix + j));
        }
    }

    for s in 0..suffix {
        ops.push(RawOp::Equal(l_mid_end + s, r_mid_end + s));
    }

    let mut result = DiffResult {
        rows: Vec::with_capacity(ops.len()),
        truncated,
        ..Default::default()
    };

    let mut idx = 0usize;
    while idx < ops.len() {
        match ops[idx] {
            RawOp::Equal(li, ri) => {
                result.equal += 1;
                result.rows.push(DiffRow {
                    left_line: Some(li + 1),
                    right_line: Some(ri + 1),
                    left_text: left_lines[li].to_string(),
                    right_text: right_lines[ri].to_string(),
                    kind: DiffKind::Equal,
                });
                idx += 1;
            }
            RawOp::Remove(_) | RawOp::Add(_) => {
                let mut rem = Vec::new();
                let mut add = Vec::new();
                while idx < ops.len() {
                    match ops[idx] {
                        RawOp::Remove(li) => rem.push(li),
                        RawOp::Add(ri) => add.push(ri),
                        RawOp::Equal(_, _) => break,
                    }
                    idx += 1;
                }
                let paired = rem.len().min(add.len());
                for k in 0..paired {
                    result.modified += 1;
                    result.rows.push(DiffRow {
                        left_line: Some(rem[k] + 1),
                        right_line: Some(add[k] + 1),
                        left_text: left_lines[rem[k]].to_string(),
                        right_text: right_lines[add[k]].to_string(),
                        kind: DiffKind::Modified,
                    });
                }
                for &li in &rem[paired..] {
                    result.removed += 1;
                    result.rows.push(DiffRow {
                        left_line: Some(li + 1),
                        right_line: None,
                        left_text: left_lines[li].to_string(),
                        right_text: String::new(),
                        kind: DiffKind::Removed,
                    });
                }
                for &ri in &add[paired..] {
                    result.added += 1;
                    result.rows.push(DiffRow {
                        left_line: None,
                        right_line: Some(ri + 1),
                        left_text: String::new(),
                        right_text: right_lines[ri].to_string(),
                        kind: DiffKind::Added,
                    });
                }
            }
        }
    }

    result
}

fn read_bounded_utf8(path: &Path) -> anyhow::Result<(String, bool)> {
    let f = std::fs::File::open(path)?;
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let mut buf = Vec::with_capacity((len.min(MAX_DIFF_BYTES)) as usize);
    f.take(MAX_DIFF_BYTES).read_to_end(&mut buf)?;
    Ok((
        String::from_utf8_lossy(&buf).into_owned(),
        len > MAX_DIFF_BYTES,
    ))
}

pub fn diff_files(left_path: &Path, right_path: &Path) -> anyhow::Result<DiffResult> {
    let (l_text, l_trunc) = read_bounded_utf8(left_path)?;
    let (r_text, r_trunc) = read_bounded_utf8(right_path)?;
    let mut res = diff_lines(&l_text, &r_text);
    res.truncated = res.truncated || l_trunc || r_trunc;
    Ok(res)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffToken {
    pub text: String,
    pub changed: bool,
}

fn tokenize_structural(line: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let ch = line[i..].chars().next().unwrap();
        if ch.is_alphanumeric() || ch == '_' {
            let start = i;
            while i < bytes.len() {
                let c = line[i..].chars().next().unwrap();
                if c.is_alphanumeric() || c == '_' {
                    i += c.len_utf8();
                } else {
                    break;
                }
            }
            tokens.push(&line[start..i]);
        } else if ch.is_whitespace() {
            let start = i;
            while i < bytes.len() {
                let c = line[i..].chars().next().unwrap();
                if c.is_whitespace() {
                    i += c.len_utf8();
                } else {
                    break;
                }
            }
            tokens.push(&line[start..i]);
        } else {
            let end = i + ch.len_utf8();
            tokens.push(&line[i..end]);
            i = end;
        }
    }
    tokens
}

/// `difftastic`-inspired inline token-level diff highlighting exact changed
/// identifiers/literals/symbols on modified lines.
pub fn diff_tokens(left: &str, right: &str) -> (Vec<DiffToken>, Vec<DiffToken>) {
    let a = tokenize_structural(left);
    let b = tokenize_structural(right);
    let m = a.len();
    let n = b.len();
    let mut dp = vec![vec![0u32; n + 1]; m + 1];
    for i in (0..m).rev() {
        for j in (0..n).rev() {
            dp[i][j] = if a[i] == b[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }
    let mut l_out = Vec::with_capacity(m);
    let mut r_out = Vec::with_capacity(n);
    let (mut i, mut j) = (0, 0);
    while i < m && j < n {
        if a[i] == b[j] {
            l_out.push(DiffToken { text: a[i].to_string(), changed: false });
            r_out.push(DiffToken { text: b[j].to_string(), changed: false });
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            l_out.push(DiffToken { text: a[i].to_string(), changed: true });
            i += 1;
        } else {
            r_out.push(DiffToken { text: b[j].to_string(), changed: true });
            j += 1;
        }
    }
    while i < m {
        l_out.push(DiffToken { text: a[i].to_string(), changed: true });
        i += 1;
    }
    while j < n {
        r_out.push(DiffToken { text: b[j].to_string(), changed: true });
        j += 1;
    }
    (l_out, r_out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_diff_tokens_highlights_changed_identifiers_only() {
        let (l, r) = diff_tokens("fn foo(a: i32)", "fn bar(a: u64)");
        let l_changed: Vec<&str> = l.iter().filter(|t| t.changed).map(|t| t.text.as_str()).collect();
        let r_changed: Vec<&str> = r.iter().filter(|t| t.changed).map(|t| t.text.as_str()).collect();
        assert_eq!(l_changed, vec!["foo", "i32"]);
        assert_eq!(r_changed, vec!["bar", "u64"]);
    }

    #[test]
    fn test_diff_lines_equal_added_removed_modified() {
        let a = "line1\nline2\nline3\nline4";
        let b = "line1\nline2_mod\nline3\nline4\nline5";
        let res = diff_lines(a, b);
        assert_eq!(res.equal, 3);
        assert_eq!(res.modified, 1);
        assert_eq!(res.added, 1);
        assert_eq!(res.removed, 0);
        assert!(!res.truncated);
    }

    #[test]
    fn test_diff_files_reads_and_compares() {
        let dir = TempDir::new().unwrap();
        let p1 = dir.path().join("a.txt");
        let p2 = dir.path().join("b.txt");
        std::fs::write(&p1, "alpha\nbeta\n").unwrap();
        std::fs::write(&p2, "alpha\ngamma\n").unwrap();
        let res = diff_files(&p1, &p2).unwrap();
        assert_eq!(res.equal, 1);
        assert_eq!(res.modified, 1);
    }
}
