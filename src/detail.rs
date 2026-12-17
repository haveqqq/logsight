//! Line detail panel state: which row the user opened, and the full text shown
//! for it. Kept out of `main.rs` so the open / close / toggle rules are
//! unit-testable without a window.
//!
//! The panel shows the *whole* line: the 32 KiB display cutoff in
//! [`crate::render`] exists to keep row layout cheap, and a single opened row
//! is laid out once, so it does not need to be clipped.

use crate::file::{self, Encoding, LineIndex};

/// Longest field value the detail tab *shows*, in characters. A structured log
/// line can carry a 100 KB blob; laying that out in the sidebar would stall the
/// frame. The complete value is still what the copy button copies.
pub const MAX_FIELD_CHARS: usize = 300;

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
        self.line = if self.line == Some(line) {
            None
        } else {
            Some(line)
        };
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

// --------------------------------------------------------------------- JSON

/// One `key / value` row of the detail tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonField {
    /// Field name; empty for a top-level value that is not an object.
    pub key: String,
    /// What the panel shows: a string without its quotes, anything else as
    /// compact JSON, cut at [`MAX_FIELD_CHARS`].
    pub display: String,
    /// The same value, complete. What the copy button puts on the clipboard.
    pub full: String,
    pub truncated: bool,
}

/// What the detail tab can say about a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JsonView {
    /// Not JSON at all: show the raw line and say so.
    Invalid,
    /// A top-level object: one row per field (`{}` gives no rows).
    Object(Vec<JsonField>),
    /// Valid JSON that is not an object (array, string, number, …).
    Value(JsonField),
}

/// Parse one log line as JSON. Structured logs (JSONL) get a field list; every
/// other line — including the very common `2024-… INFO {…}` prefix form, which
/// is not valid JSON as a whole — only gets the raw text.
///
/// Only the top level is flattened: a nested object stays one row, rendered as
/// compact JSON, because that is what makes a deep payload scannable.
pub fn json_view(text: &str) -> JsonView {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text.trim()) else {
        return JsonView::Invalid;
    };
    match value {
        serde_json::Value::Object(map) => JsonView::Object(
            map.into_iter()
                .map(|(key, value)| JsonField::new(key, &value))
                .collect(),
        ),
        other => JsonView::Value(JsonField::new(String::new(), &other)),
    }
}

impl JsonField {
    fn new(key: String, value: &serde_json::Value) -> JsonField {
        let full = match value {
            // Strings read better without the quoting the log already implies.
            serde_json::Value::String(s) => s.clone(),
            other => serde_json::to_string(other).unwrap_or_default(),
        };
        let display = truncate_chars(&full, MAX_FIELD_CHARS);
        JsonField {
            key,
            truncated: display.len() < full.len(),
            display,
            full,
        }
    }
}

/// Cut `s` to at most `max` characters, marking the cut with `…`.
pub fn truncate_chars(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((cut, _)) => {
            let mut out = String::with_capacity(cut + 3);
            out.push_str(&s[..cut]);
            out.push('…');
            out
        }
        None => s.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::file::Source;
    use crate::render::{truncate_for_display, MAX_LINE_BYTES};

    /// Index `bytes` through the real mmap path and hand back the mapping.
    fn indexed(
        name: &str,
        bytes: &[u8],
    ) -> (std::sync::Arc<file::Mapped>, LineIndex, std::path::PathBuf) {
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
        assert!(
            text.ends_with(" TAIL-MARKER"),
            "the tail of the line must survive"
        );
        // The row itself is clipped; only the panel gets the whole line.
        let (shown, omitted) = truncate_for_display(&text);
        assert_eq!(shown.len(), MAX_LINE_BYTES);
        assert!(omitted.unwrap() > 0);

        // And the line after it is untouched.
        assert_eq!(
            full_text(&data, &idx, Encoding::Utf8, 1).as_deref(),
            Some("after")
        );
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

    // ------------------------------------------------------------- JSON

    fn object_rows(view: JsonView) -> Vec<(String, String)> {
        match view {
            JsonView::Object(rows) => rows.into_iter().map(|f| (f.key, f.full)).collect(),
            other => panic!("expected an object, got {other:?}"),
        }
    }

    #[test]
    fn objects_become_key_value_rows() {
        let rows = object_rows(json_view(
            r#"{"time":"2024-05-12T08:31:07Z","level":"error","status":500,"ok":false,"none":null}"#,
        ));
        // BTreeMap ordering: the field order is stable, not source order.
        assert_eq!(
            rows,
            vec![
                ("level".into(), "error".into()),
                ("none".into(), "null".into()),
                ("ok".into(), "false".into()),
                ("status".into(), "500".into()),
                ("time".into(), "2024-05-12T08:31:07Z".into()),
            ]
        );
        // Leading/trailing whitespace around the line is not part of the JSON.
        assert!(matches!(json_view("  {\"a\":1}  "), JsonView::Object(_)));
        assert_eq!(object_rows(json_view("{}")), Vec::new());
    }

    #[test]
    fn nested_values_stay_one_compact_row() {
        let rows = object_rows(json_view(
            r#"{"user":{"id":7,"name":"ann"},"tags":["a","b"],"deep":[{"x":1}]}"#,
        ));
        assert_eq!(rows[0].0, "deep");
        assert_eq!(rows[0].1, r#"[{"x":1}]"#);
        assert_eq!(rows[1], ("tags".into(), r#"["a","b"]"#.into()));
        assert_eq!(rows[2], ("user".into(), r#"{"id":7,"name":"ann"}"#.into()));
        // No whitespace inside the compact rendering.
        assert!(!rows[2].1.contains(": "));
    }

    #[test]
    fn arrays_and_scalars_are_valid_json_but_not_objects() {
        match json_view("[1,2,3]") {
            JsonView::Value(f) => {
                assert_eq!(f.key, "");
                assert_eq!(f.full, "[1,2,3]");
                assert!(!f.truncated);
            }
            other => panic!("expected a value, got {other:?}"),
        }
        match json_view("42") {
            JsonView::Value(f) => assert_eq!(f.full, "42"),
            other => panic!("expected a value, got {other:?}"),
        }
        match json_view("\"plain string\"") {
            JsonView::Value(f) => assert_eq!(f.full, "plain string"),
            other => panic!("expected a value, got {other:?}"),
        }
    }

    #[test]
    fn broken_or_prefixed_json_is_not_json() {
        for text in [
            "2024-05-12T08:31:07Z INFO  [main] handled request",
            r#"2024-05-12T08:31:07Z {"level":"error"}"#,
            r#"{"level":"error",}"#,
            r#"{"level":""#,
            "",
        ] {
            assert_eq!(json_view(text), JsonView::Invalid, "{text:?}");
        }
    }

    #[test]
    fn long_values_are_cut_for_display_but_kept_for_copy() {
        let payload = "x".repeat(MAX_FIELD_CHARS * 10);
        let line = format!(r#"{{"blob":"{payload}","short":"ok"}}"#);
        let rows = match json_view(&line) {
            JsonView::Object(rows) => rows,
            other => panic!("expected an object, got {other:?}"),
        };
        let blob = &rows[0];
        assert_eq!(blob.key, "blob");
        assert!(blob.truncated);
        assert_eq!(
            blob.display.chars().count(),
            MAX_FIELD_CHARS + 1,
            "cut plus …"
        );
        assert!(blob.display.ends_with('…'));
        assert_eq!(blob.full, payload, "copy keeps every byte");
        // A value that only just fits is not marked as truncated.
        assert!(!rows[1].truncated);
        assert_eq!(rows[1].display, "ok");
    }

    #[test]
    fn character_truncation_never_splits_a_character() {
        let s = "中文".repeat(10);
        assert_eq!(truncate_chars(&s, 100), s);
        assert_eq!(truncate_chars(&s, 2), "中文…");
        assert_eq!(truncate_chars(&s, 0), "…");
        assert_eq!(truncate_chars("", 5), "");
        let cut = truncate_chars(&s, 3);
        assert_eq!(cut, "中文中…");
        assert!(cut.chars().count() == 4);
    }
}
