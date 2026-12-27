//! Offline Natural Language Search translator (`Files-community v4.4` parity).
//!
//! Converts plain-English queries like `"large videos from last week"` or
//! `"pdf files modified today"` into structured AQS filter strings accepted by
//! `SearchService::evaluate_file_item` with zero network calls or ML overhead.

/// Translate a natural-language search query into structured AQS filter syntax.
///
/// Returns `None` when the input is empty, already uses AQS `key:value` syntax,
/// or contains no recognizable structured filters (so callers pass it through unchanged).
pub fn translate_natural_language_query(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.contains(':') {
        return None;
    }

    let lower = trimmed.to_ascii_lowercase();
    let words: Vec<&str> = lower.split_whitespace().collect();
    if words.is_empty() {
        return None;
    }

    let mut filters: Vec<String> = Vec::new();
    let mut keywords: Vec<String> = Vec::new();
    let mut i = 0;

    while i < words.len() {
        let w = words[i].trim_matches(|c: char| !c.is_alphanumeric() && c != '.');

        // Multi-word date phrases
        if i + 1 < words.len() {
            let next = words[i + 1].trim_matches(|c: char| !c.is_alphanumeric());
            match (w, next) {
                ("this", "week") | ("last", "week") => {
                    filters.push("modified:thisweek".to_string());
                    i += 2;
                    continue;
                }
                ("this", "month") | ("last", "month") => {
                    filters.push("modified:thismonth".to_string());
                    i += 2;
                    continue;
                }
                ("this", "year") | ("last", "year") => {
                    filters.push("modified:thisyear".to_string());
                    i += 2;
                    continue;
                }
                ("over", val) if is_size_token(val) => {
                    filters.push(format!("size:>{val}"));
                    i += 2;
                    continue;
                }
                ("under", val) if is_size_token(val) => {
                    filters.push(format!("size:<{val}"));
                    i += 2;
                    continue;
                }
                _ => {}
            }
        }

        // Three-word size phrases: "bigger than 10mb", "larger than 50mb", "smaller than 1mb"
        if i + 2 < words.len() {
            let w2 = words[i + 1].trim_matches(|c: char| !c.is_alphanumeric());
            let w3 = words[i + 2].trim_matches(|c: char| !c.is_alphanumeric());
            if w2 == "than" && is_size_token(w3) {
                if matches!(w, "bigger" | "larger" | "greater") {
                    filters.push(format!("size:>{w3}"));
                    i += 3;
                    continue;
                }
                if matches!(w, "smaller" | "less") {
                    filters.push(format!("size:<{w3}"));
                    i += 3;
                    continue;
                }
            }
        }

        // Single-word filters
        match w {
            "video" | "videos" | "movie" | "movies" => filters.push("kind:video".to_string()),
            "image" | "images" | "photo" | "photos" | "picture" | "pictures" => {
                filters.push("kind:image".to_string())
            }
            "audio" | "music" | "song" | "songs" => filters.push("kind:audio".to_string()),
            "document" | "documents" | "doc" | "docs" => filters.push("kind:document".to_string()),
            "archive" | "archives" | "zip" | "zips" => filters.push("kind:archive".to_string()),
            "folder" | "folders" | "directory" | "directories" => {
                filters.push("is:folder".to_string())
            }
            "pdf" | "pdfs" => filters.push("ext:pdf".to_string()),
            "rust" => filters.push("ext:rs".to_string()),
            "markdown" => filters.push("ext:md".to_string()),
            "large" | "big" | "huge" => filters.push("size:>50mb".to_string()),
            "small" | "tiny" => filters.push("size:<100kb".to_string()),
            "empty" => filters.push("size:0".to_string()),
            "today" => filters.push("modified:today".to_string()),
            "yesterday" => filters.push("modified:yesterday".to_string()),
            // Filler stopwords dropped only when we actually produce filters
            "files" | "file" | "from" | "modified" | "created" | "in" | "the" | "my" | "all"
            | "show" | "find" | "with" | "that" | "are" | "me" | "on" | "of" => {}
            other if !other.is_empty() => keywords.push(other.to_string()),
            _ => {}
        }

        i += 1;
    }

    if filters.is_empty() {
        return None;
    }

    let mut out = filters;
    out.extend(keywords);
    Some(out.join(" "))
}

fn is_size_token(tok: &str) -> bool {
    let lower = tok.to_ascii_lowercase();
    let digit_end = lower
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(lower.len());
    if digit_end == 0 {
        return false;
    }
    let unit = &lower[digit_end..];
    matches!(unit, "b" | "kb" | "mb" | "gb" | "tb" | "kib" | "mib" | "gib")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_translate_structured_phrases() {
        assert_eq!(
            translate_natural_language_query("large videos from last week").as_deref(),
            Some("size:>50mb kind:video modified:thisweek")
        );
        assert_eq!(
            translate_natural_language_query("pdf files modified today").as_deref(),
            Some("ext:pdf modified:today")
        );
        assert_eq!(
            translate_natural_language_query("images bigger than 10mb").as_deref(),
            Some("kind:image size:>10mb")
        );
        assert_eq!(
            translate_natural_language_query("budget report modified today").as_deref(),
            Some("modified:today budget report")
        );
    }

    #[test]
    fn test_passthrough_for_aqs_and_plain_keywords() {
        assert!(translate_natural_language_query("").is_none());
        assert!(translate_natural_language_query("kind:image").is_none());
        assert!(translate_natural_language_query("readme").is_none());
        assert!(translate_natural_language_query("hello world").is_none());
    }
}
