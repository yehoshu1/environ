//! Managed loader block markers shared by every shell startup file.
//!
//! The parser is line based and tolerant of CRLF. It refuses anything ambiguous:
//! a lone marker, duplicate markers, or reversed markers are errors so Environ
//! never silently rewrites the wrong region of a user's dotfile.

use environ_core::{LOADER_END, LOADER_START};
use thiserror::Error;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum MarkerError {
    #[error("only one Environ loader marker was found")]
    LoneMarker,
    #[error("multiple Environ loader marker pairs were found")]
    DuplicateMarkers,
    #[error("Environ loader markers are in the wrong order")]
    ReversedMarkers,
    #[error("Environ loader block is malformed")]
    Malformed,
}

fn line_body(line: &str) -> &str {
    line.trim_end_matches('\n').trim_end_matches('\r')
}

/// Detects whether a file predominantly uses CRLF line endings.
pub fn detect_newline(existing: &str) -> &'static str {
    let crlf = existing.matches("\r\n").count();
    let lf = existing.matches('\n').count();
    if crlf > 0 && crlf == lf { "\r\n" } else { "\n" }
}

fn normalize_newlines(text: &str, nl: &str) -> String {
    let lf = text.replace("\r\n", "\n");
    if nl == "\n" { lf } else { lf.replace('\n', nl) }
}

fn marker_indices(existing: &str) -> (Vec<usize>, Vec<usize>) {
    let mut starts = Vec::new();
    let mut ends = Vec::new();
    for (idx, line) in existing.split_inclusive('\n').enumerate() {
        let body = line_body(line).trim();
        if body == LOADER_START {
            starts.push(idx);
        } else if body == LOADER_END {
            ends.push(idx);
        }
    }
    (starts, ends)
}

/// Returns true if the file contains a complete or partial Environ loader marker.
pub fn contains_any_marker(existing: &str) -> bool {
    let (starts, ends) = marker_indices(existing);
    !starts.is_empty() || !ends.is_empty()
}

/// Validates the marker structure and returns `(start_line, end_line)` when a block exists.
pub fn find_loader_block(existing: &str) -> Result<Option<(usize, usize)>, MarkerError> {
    let (starts, ends) = marker_indices(existing);
    match (starts.len(), ends.len()) {
        (0, 0) => Ok(None),
        (1, 1) => {
            if starts[0] < ends[0] {
                Ok(Some((starts[0], ends[0])))
            } else {
                Err(MarkerError::ReversedMarkers)
            }
        }
        (0, _) | (_, 0) => Err(MarkerError::LoneMarker),
        _ => Err(MarkerError::DuplicateMarkers),
    }
}

fn block_with_newline(block: &str, nl: &str) -> String {
    let trimmed = block.trim_end_matches(['\r', '\n']);
    let mut out = normalize_newlines(trimmed, nl);
    out.push_str(nl);
    out
}

/// Inserts a new loader block at the end of the file, or replaces the existing block in place.
///
/// The operation is idempotent: applying the same block twice yields identical content.
pub fn upsert_loader_block(existing: &str, block: &str) -> Result<String, MarkerError> {
    if block.trim().is_empty() {
        return Err(MarkerError::Malformed);
    }
    let nl = detect_newline(existing);
    let block = block_with_newline(block, nl);
    let lines: Vec<&str> = existing.split_inclusive('\n').collect();
    match find_loader_block(existing)? {
        None => {
            let mut out = existing.to_string();
            if !out.is_empty() && !out.ends_with('\n') {
                out.push_str(nl);
            }
            out.push_str(&block);
            Ok(out)
        }
        Some((start, end)) => {
            let mut out = String::new();
            for line in &lines[..start] {
                out.push_str(line);
            }
            out.push_str(&block);
            for line in &lines[end + 1..] {
                out.push_str(line);
            }
            Ok(out)
        }
    }
}

/// Removes a valid loader block. Returns `Ok(None)` when no block exists.
pub fn remove_loader_block(existing: &str) -> Result<Option<String>, MarkerError> {
    let lines: Vec<&str> = existing.split_inclusive('\n').collect();
    match find_loader_block(existing)? {
        None => Ok(None),
        Some((start, end)) => {
            let mut out = String::new();
            for line in &lines[..start] {
                out.push_str(line);
            }
            for line in &lines[end + 1..] {
                out.push_str(line);
            }
            Ok(Some(out))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use environ_core::{LOADER_END, LOADER_START};

    fn sample_block(nl: &str) -> String {
        [
            LOADER_START,
            "if [ -r '/tmp/x.sh' ]; then",
            "    . '/tmp/x.sh'",
            "fi",
            LOADER_END,
        ]
        .join(nl)
    }

    #[test]
    fn appends_and_is_idempotent() {
        let existing = "export A=1\n";
        let block = sample_block("\n");
        let once = upsert_loader_block(existing, &block).unwrap();
        assert_eq!(
            once,
            format!(
                "export A=1\n{LOADER_START}\nif [ -r '/tmp/x.sh' ]; then\n    . '/tmp/x.sh'\nfi\n{LOADER_END}\n"
            )
        );
        let twice = upsert_loader_block(&once, &block).unwrap();
        assert_eq!(once, twice);
    }

    #[test]
    fn missing_trailing_newline_is_handled() {
        let existing = "export A=1";
        let block = sample_block("\n");
        let once = upsert_loader_block(existing, &block).unwrap();
        assert!(once.starts_with("export A=1\n"));
        assert!(once.ends_with('\n'));
        assert_eq!(upsert_loader_block(&once, &block).unwrap(), once);
    }

    #[test]
    fn empty_file_gets_block() {
        let once = upsert_loader_block("", &sample_block("\n")).unwrap();
        assert!(once.starts_with(LOADER_START));
        assert!(once.ends_with(&format!("{LOADER_END}\n")));
    }

    #[test]
    fn replaces_in_place_preserving_surrounding_content() {
        let existing = "before\nafter-removed\n";
        let once = upsert_loader_block(existing, &sample_block("\n")).unwrap();
        let new_block = [LOADER_START, "source '/new/path'", LOADER_END].join("\n");
        let replaced = upsert_loader_block(&once, &new_block).unwrap();
        assert!(replaced.contains("source '/new/path'"));
        assert!(!replaced.contains("/tmp/x.sh"));
        assert!(replaced.starts_with("before\nafter-removed\n"));

        let with_tail = format!("{replaced}tail line\n");
        let replaced2 = upsert_loader_block(&with_tail, &new_block).unwrap();
        assert!(replaced2.ends_with("tail line\n"));
        assert!(replaced2.find(LOADER_START).unwrap() < replaced2.find("tail line").unwrap());
    }

    #[test]
    fn crlf_is_preserved() {
        let existing = "export A=1\r\nexport B=2\r\n";
        let once = upsert_loader_block(existing, &sample_block("\n")).unwrap();
        assert!(once.contains("export B=2\r\n"));
        assert!(once.contains(&format!("{LOADER_START}\r\n")));
        assert!(once.contains(&format!("{LOADER_END}\r\n")));
        assert!(!once.replace("\r\n", "").contains('\n'));
    }

    #[test]
    fn removes_restoring_original() {
        let existing = "line 1\nline 2\n";
        let once = upsert_loader_block(existing, &sample_block("\n")).unwrap();
        let removed = remove_loader_block(&once).unwrap().unwrap();
        assert_eq!(removed, existing);
        assert_eq!(remove_loader_block(existing).unwrap(), None);
    }

    #[test]
    fn removes_block_from_middle() {
        let existing = format!("top\n{}\nbottom\n", sample_block("\n"));
        let removed = remove_loader_block(&existing).unwrap().unwrap();
        assert_eq!(removed, "top\nbottom\n");
    }

    #[test]
    fn malformed_markers_are_errors() {
        let lone = format!("a\n{LOADER_START}\nb\n");
        assert_eq!(
            upsert_loader_block(&lone, &sample_block("\n")),
            Err(MarkerError::LoneMarker)
        );
        assert_eq!(remove_loader_block(&lone), Err(MarkerError::LoneMarker));
        let reversed = format!("a\n{LOADER_END}\nb\n{LOADER_START}\n");
        assert_eq!(
            upsert_loader_block(&reversed, &sample_block("\n")),
            Err(MarkerError::ReversedMarkers)
        );
        let duplicate =
            format!("{LOADER_START}\na\n{LOADER_END}\n{LOADER_START}\nb\n{LOADER_END}\n");
        assert_eq!(
            upsert_loader_block(&duplicate, &sample_block("\n")),
            Err(MarkerError::DuplicateMarkers)
        );
    }

    #[test]
    fn unrelated_mentions_are_not_markers() {
        let existing = "# mention of environ:managed-loader in prose is fine\nexport A=1\n";
        assert!(!contains_any_marker(existing));
        let out = upsert_loader_block(existing, &sample_block("\n")).unwrap();
        assert_eq!(remove_loader_block(&out).unwrap().unwrap(), existing);
    }
}
