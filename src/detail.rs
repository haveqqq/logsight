//! Line detail panel state: which row the user opened, and the full text shown
//! for it. Kept out of `main.rs` so the open / close / toggle rules are
//! unit-testable without a window.
//!
//! The panel shows the *whole* line: the 32 KiB display cutoff in
//! [`crate::render`] exists to keep row layout cheap, and a single opened row
//! is laid out once, so it does not need to be clipped.

use crate::file::{self, Encoding, LineIndex};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct DetailState {
    line: Option<usize>,
}

impl DetailState {
    pub const fn new() -> Self {
        DetailState { line: None }
    }

    /// The selected line, if the panel is open.
    pub const fn line(self) -> Option<usize> {
        self.line
    }

    pub const fn is_open(self) -> bool {
        self.line.is_some()
    }

    /// Open `line`, or close the panel when it is already the selected one
    /// (clicking the same row twice is a toggle).
    pub fn toggle(&mut self, line: usize) {
        self.line = if self.line == Some(line) { None } else { Some(line) };
    }

    pub fn open(&mut self, line: usize) {
        self.line = Some(line);
    }

    pub fn close(&mut self) {
        self.line = None;
    }
}

/// Full text of `line`: decoded from the raw bytes with the file encoding
/// (invalid bytes become `U+FFFD`), never truncated.
///
/// `None` when the line no longer exists — the file shrank or was re-indexed
/// since the row was clicked, so the caller closes the panel.
pub fn full_text(data: &[u8], idx: &LineIndex, enc: Encoding, line: usize) -> Option<String> {
    file::line_text(data, idx, enc, line)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::file::Source;
    use crate::render::{truncate_for_display, MAX_LINE_BYTES};

    /// Index `bytes` through the real mmap path and hand back the mapping.
    fn indexed(name: &str, bytes: &[u8]) -> (std::sync::Arc<file::Mapped>, LineIndex, std::path::PathBuf) {
        let dir = std::env::temp_dir().join("logsight-tests");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        let src = Source::open(&path).unwrap();
        let m = Mutex::new(LineIndex::new());
        file::index_range(&src.data, 0, src.len, src.enc, &m, &|| false);
        let idx = m.into_inner().unwrap();
        (src.data.clone(), idx, path)
    }

    #[test]
    fn opens_closes_and_toggles_the_same_row() {
        let mut d = DetailState::new();
        assert!(!d.is_open());
        assert_eq!(d.line(), None);

        d.toggle(7);
        assert!(d.is_open());
        assert_eq!(d.line(), Some(7), "row 7 is the selection");

        // Same row again: closed.
        d.toggle(7);
        assert!(!d.is_open());
        assert_eq!(d.line(), None);

        // Another row while open: switches instead of closing.
        d.toggle(3);
        d.toggle(9);
        assert_eq!(d.line(), Some(9));

        d.close();
        assert!(!d.is_open());
        d.open(1);
        assert_eq!(d.line(), Some(1));
    }

    #[test]
    fn full_text_is_not_truncated_at_the_display_cutoff() {
        let mut line = String::from("INFO  long payload: ");
        line.push_str(&"x".repeat(100 * 1024));
        line.push_str(" TAIL-MARKER");
        let mut body = line.clone().into_bytes();
        body.push(b'\n');
        body.extend_from_slice(b"after\n");
        let (data, idx, path) = indexed("detail-long.log", &body);

        let text = full_text(&data, &idx, Encoding::Utf8, 0).unwrap();
        assert_eq!(text.len(), line.len());
        assert!(text.len() > MAX_LINE_BYTES);
        assert!(text.ends_with(" TAIL-MARKER"), "the tail of the line must survive");
        // The row itself is clipped; only the panel gets the whole line.
        let (shown, omitted) = truncate_for_display(&text);
        assert_eq!(shown.len(), MAX_LINE_BYTES);
        assert!(omitted.unwrap() > 0);

        // And the line after it is untouched.
        assert_eq!(full_text(&data, &idx, Encoding::Utf8, 1).as_deref(), Some("after"));
        // Out-of-range lines have no detail.
        assert_eq!(full_text(&data, &idx, Encoding::Utf8, 2), None);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn invalid_bytes_become_replacement_characters() {
        let (data, idx, path) = indexed("detail-invalid.log", b"ok \xff\xfe broken\n");
        let text = full_text(&data, &idx, Encoding::Utf8, 0).unwrap();
        assert_eq!(text, "ok \u{fffd}\u{fffd} broken");
        let _ = std::fs::remove_file(path);
    }
}
