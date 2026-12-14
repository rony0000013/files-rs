use std::cmp::Ordering;

/// Zero-allocation, case-insensitive natural alphanumeric comparator
/// (equivalent to Windows `StrCmpLogicalW`, cross-platform).
/// Ensures `"file2.txt" < "file10.txt"` without allocating lowercase `String`s inside `sort_by`.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let ba = a.as_bytes();
    let bb = b.as_bytes();
    let mut i = 0usize;
    let mut j = 0usize;

    loop {
        // Fast path over equal ASCII non-digit prefixes (common case for filenames).
        while i < ba.len() && j < bb.len() {
            let ca = ba[i];
            let cb = bb[j];
            if ca.is_ascii_digit() && cb.is_ascii_digit() {
                break;
            }
            let la = ca.to_ascii_lowercase();
            let lb = cb.to_ascii_lowercase();
            if la != lb {
                return la.cmp(&lb);
            }
            i += 1;
            j += 1;
        }

        if i == ba.len() && j == bb.len() {
            return Ordering::Equal;
        }
        if i == ba.len() {
            return Ordering::Less;
        }
        if j == bb.len() {
            return Ordering::Greater;
        }

        // Both ba[i] and bb[j] are ASCII digits here.
        let mut zeros_a = 0usize;
        while i < ba.len() && ba[i] == b'0' {
            i += 1;
            zeros_a += 1;
        }
        let mut zeros_b = 0usize;
        while j < bb.len() && bb[j] == b'0' {
            j += 1;
            zeros_b += 1;
        }

        let mut len_a = 0usize;
        let mut len_b = 0usize;
        let mut first_diff = Ordering::Equal;

        loop {
            let da = (i < ba.len() && ba[i].is_ascii_digit()).then(|| ba[i]);
            let db = (j < bb.len() && bb[j].is_ascii_digit()).then(|| bb[j]);
            match (da, db) {
                (Some(x), Some(y)) => {
                    i += 1;
                    j += 1;
                    len_a += 1;
                    len_b += 1;
                    if first_diff == Ordering::Equal && x != y {
                        first_diff = x.cmp(&y);
                    }
                }
                (Some(_), None) => {
                    i += 1;
                    len_a += 1;
                }
                (None, Some(_)) => {
                    j += 1;
                    len_b += 1;
                }
                (None, None) => break,
            }
        }

        match len_a.cmp(&len_b) {
            Ordering::Equal => {
                if first_diff != Ordering::Equal {
                    return first_diff;
                }
                if zeros_a != zeros_b {
                    return zeros_a.cmp(&zeros_b);
                }
            }
            non_eq => return non_eq,
        }
    }
}
