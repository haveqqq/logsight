//! Streaming, cancellable line scanning: literal / regex search and the
//! generic filter pass used to build the visible-line list.
//!
//! Each scan walks the mmap with `memchr` (never allocating a `String` per
//! line), publishes byte progress every [`PUBLISH_BYTES`] and polls a cancel
//! flag at the same points, so a 1 GB scan stays interruptible.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use memchr::{memchr, memchr2, memmem};
use regex::bytes::Regex;

use crate::file::{self, Encoding};

/// How often progress is published and cancellation is polled.
const PUBLISH_BYTES: usize = 1 << 20;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub text: String,
    pub regex: bool,
    pub case_sensitive: bool,
}

impl Query {
    pub fn new(text: impl Into<String>, regex: bool, case_sensitive: bool) -> Query {
        Query {
            text: text.into(),
            regex,
            case_sensitive,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty()
    }
}

#[derive(Clone, Debug)]
pub enum Matcher {
    /// Case-sensitive literal, SIMD-accelerated by memchr's memmem.
    LiteralCs(memmem::Finder<'static>),
    /// ASCII case-insensitive literal (non-ASCII bytes compare exactly).
    LiteralCi(Vec<u8>),
    Regex(Regex),
}

impl Matcher {
    pub fn new(q: &Query) -> Result<Matcher, String> {
        if q.text.is_empty() {
            return Err("empty query".into());
        }
        if q.regex {
            let re = regex::bytes::RegexBuilder::new(&q.text)
                .case_insensitive(!q.case_sensitive)
                .size_limit(64 << 20)
                .build()
                .map_err(|e| format!("regex: {e}"))?;
            Ok(Matcher::Regex(re))
        } else if q.case_sensitive {
            Ok(Matcher::LiteralCs(
                memmem::Finder::new(q.text.as_bytes()).into_owned(),
            ))
        } else {
            Ok(Matcher::LiteralCi(q.text.as_bytes().to_vec()))
        }
    }

    /// First match at or after `at`.
    pub fn find_at(&self, hay: &[u8], at: usize) -> Option<usize> {
        if at > hay.len() {
            return None;
        }
        match self {
            Matcher::LiteralCs(f) => f.find(&hay[at..]).map(|p| p + at),
            Matcher::LiteralCi(n) => find_ci(&hay[at..], n).map(|p| p + at),
            Matcher::Regex(re) => re.find(&hay[at..]).map(|m| at + m.start()),
        }
    }

    pub fn is_match(&self, hay: &[u8]) -> bool {
        match self {
            Matcher::LiteralCs(f) => f.find(hay).is_some(),
            Matcher::LiteralCi(n) => find_ci(hay, n).is_some(),
            Matcher::Regex(re) => re.is_match(hay),
        }
    }

    /// Match spans inside one line, for in-place highlighting.
    pub fn spans(&self, hay: &[u8], limit: usize) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        let mut at = 0usize;
        while out.len() < limit {
            let Some(p) = self.find_at(hay, at) else {
                break;
            };
            let (s, e) = match self {
                Matcher::Regex(re) => {
                    let m = re.find_at(hay, p);
                    match m {
                        Some(m) => (m.start(), m.end()),
                        None => break,
                    }
                }
                Matcher::LiteralCs(f) => (p, p + f.needle().len()),
                Matcher::LiteralCi(n) => (p, p + n.len()),
            };
            if e <= s {
                at = s + 1;
                if at > hay.len() {
                    break;
                }
                continue;
            }
            out.push((s, e));
            at = e;
        }
        out
    }
}

/// ASCII case-insensitive literal search.
fn find_ci(hay: &[u8], needle: &[u8]) -> Option<usize> {
    let n = needle.len();
    if n == 0 || n > hay.len() {
        return None;
    }
    let b0 = needle[0];
    let lo = b0.to_ascii_lowercase();
    let up = b0.to_ascii_uppercase();
    let last = hay.len() - n;
    let mut i = 0;
    while i <= last {
        let rel = if lo != up {
            memchr2(lo, up, &hay[i..=last])?
        } else {
            memchr(b0, &hay[i..=last])?
        };
        let p = i + rel;
        if hay[p..p + n].eq_ignore_ascii_case(needle) {
            return Some(p);
        }
        i = p + 1;
    }
    None
}

/// Cancellation + progress handles shared with the scanning thread.
#[derive(Clone, Default)]
pub struct ScanCtl {
    pub cancel: Arc<AtomicBool>,
    pub progress: Arc<AtomicU64>,
    pub total: u64,
}

impl ScanCtl {
    pub fn new(total: u64) -> ScanCtl {
        ScanCtl {
            cancel: Arc::new(AtomicBool::new(false)),
            progress: Arc::new(AtomicU64::new(0)),
            total,
        }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    pub fn fraction(&self) -> f32 {
        if self.total == 0 {
            1.0
        } else {
            (self.progress.load(Ordering::Relaxed) as f64 / self.total as f64).min(1.0) as f32
        }
    }
}

/// Walk every line and collect the line numbers whose bytes satisfy `pred`.
/// Returns `None` when cancelled.
pub fn scan_lines(
    data: &[u8],
    enc: Encoding,
    ctl: &ScanCtl,
    pred: &mut dyn FnMut(usize, &[u8]) -> bool,
) -> Option<Vec<usize>> {
    if ctl.cancelled() {
        return None;
    }
    let nl_w = enc.nl_width();
    let mut out = Vec::new();
    let mut pos = 0usize;
    let mut line = 0usize;
    let mut reported = 0usize;
    while pos < data.len() {
        if pos - reported >= PUBLISH_BYTES {
            ctl.progress.store(pos as u64, Ordering::Relaxed);
            reported = pos;
            if ctl.cancelled() {
                return None;
            }
        }
        let (end, next) = match file::find_nl(&data[pos..], enc) {
            Some(n) => (pos + n, pos + n + nl_w),
            None => (data.len(), data.len()),
        };
        let mut content_end = end;
        if nl_w == 1 {
            if content_end > pos && data[content_end - 1] == b'\r' {
                content_end -= 1;
            }
        }
        if pred(line, &data[pos..content_end]) {
            out.push(line);
        }
        line += 1;
        pos = next;
    }
    ctl.progress.store(data.len() as u64, Ordering::Relaxed);
    Some(out)
}

/// Run a search and return matching line numbers. `None` = cancelled.
pub fn search_lines(data: &[u8], enc: Encoding, m: &Matcher, ctl: &ScanCtl) -> Option<Vec<usize>> {
    scan_lines(data, enc, ctl, &mut |_, line| m.is_match(line))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_case_variants() {
        let hay = b"hello Hello HELLO";
        assert_eq!(find_ci(hay, b"hello"), Some(0));
        assert_eq!(find_ci(hay, b"hello"), Some(0));
        assert_eq!(find_ci(b"xx Hello", b"hello"), Some(3));
        assert_eq!(find_ci(b"xx hello", b"HELLO"), Some(3));
        assert_eq!(find_ci(b"nothing", b"hello"), None);
    }

    #[test]
    fn matcher_modes() {
        let cs = Matcher::new(&Query::new("error", false, true)).unwrap();
        let ci = Matcher::new(&Query::new("error", false, false)).unwrap();
        let re = Matcher::new(&Query::new(r"ERR\w+", true, true)).unwrap();
        assert!(!cs.is_match(b"ERROR boom"));
        assert!(ci.is_match(b"ERROR boom"));
        assert!(re.is_match(b"ERROR boom"));
        assert!(!re.is_match(b"error"));
    }

    #[test]
    fn spans_finds_matches() {
        let ci = Matcher::new(&Query::new("ab", false, false)).unwrap();
        assert_eq!(ci.spans(b"xabxABx", 10), vec![(1, 3), (4, 6)]);
        let re = Matcher::new(&Query::new(r"\d+", true, true)).unwrap();
        assert_eq!(re.spans(b"a12b345", 10), vec![(1, 3), (4, 7)]);
    }

    #[test]
    fn invalid_regex_reports_error() {
        assert!(Matcher::new(&Query::new("(", true, true)).is_err());
    }

    #[test]
    fn scan_reports_line_numbers_and_cancels() {
        let data = b"a\nERROR one\nb\nERROR two\n";
        let m = Matcher::new(&Query::new("ERROR", false, true)).unwrap();
        let ctl = ScanCtl::new(data.len() as u64);
        let hits = search_lines(data, Encoding::Utf8, &m, &ctl).unwrap();
        assert_eq!(hits, vec![1, 3]);

        ctl.cancel();
        assert_eq!(search_lines(data, Encoding::Utf8, &m, &ctl), None);
    }
}
