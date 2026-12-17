//! Log level detection and counting.
//!
//! Classification works on raw bytes (no decode) so it can run inside the
//! background index pass without allocating. Only the first `SCAN_LIMIT`
//! bytes of a line are inspected, which is where every common log format
//! puts its level token (syslog, log4j/logback, python logging, JSONL
//! with level near the start).

/// How many leading bytes of a line are inspected for a level keyword.
pub const SCAN_LIMIT: usize = 160;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Level {
    Error,
    Warn,
    Info,
    Debug,
    Trace,
    Unknown,
}

pub const COUNT: usize = 6;

pub const ALL: [Level; COUNT] = [
    Level::Error,
    Level::Warn,
    Level::Info,
    Level::Debug,
    Level::Trace,
    Level::Unknown,
];

/// Every level except `Unknown`: the ones a log actually declares, and the ones
/// the density map and its chips name.
pub const KNOWN: [Level; COUNT - 1] = [
    Level::Error,
    Level::Warn,
    Level::Info,
    Level::Debug,
    Level::Trace,
];

impl Level {
    pub const fn label(self) -> &'static str {
        match self {
            Level::Error => "ERROR",
            Level::Warn => "WARN",
            Level::Info => "INFO",
            Level::Debug => "DEBUG",
            Level::Trace => "TRACE",
            Level::Unknown => "OTHER",
        }
    }

    pub const fn idx(self) -> usize {
        match self {
            Level::Error => 0,
            Level::Warn => 1,
            Level::Info => 2,
            Level::Debug => 3,
            Level::Trace => 4,
            Level::Unknown => 5,
        }
    }

    pub const fn from_idx(i: usize) -> Level {
        match i {
            0 => Level::Error,
            1 => Level::Warn,
            2 => Level::Info,
            3 => Level::Debug,
            4 => Level::Trace,
            _ => Level::Unknown,
        }
    }

    /// A line "has" a level only if it is not Unknown.
    pub const fn is_known(self) -> bool {
        !matches!(self, Level::Unknown)
    }
}

#[inline]
fn eq_ci(hay: &[u8], needle: &[u8]) -> bool {
    hay.len() >= needle.len() && hay[..needle.len()].eq_ignore_ascii_case(needle)
}

/// Classify the level of a raw log line. ASCII case-insensitive.
pub fn classify(line: &[u8]) -> Level {
    let n = line.len().min(SCAN_LIMIT);
    let s = &line[..n];
    let mut i = 0;
    while i < s.len() {
        match s[i] {
            b'e' | b'E' => {
                if eq_ci(&s[i..], b"error") {
                    return Level::Error;
                }
            }
            b'f' | b'F' => {
                if eq_ci(&s[i..], b"fatal") {
                    return Level::Error;
                }
            }
            b'c' | b'C' => {
                if eq_ci(&s[i..], b"critical") || eq_ci(&s[i..], b"crit") {
                    return Level::Error;
                }
            }
            b's' | b'S' => {
                if eq_ci(&s[i..], b"severe") {
                    return Level::Error;
                }
            }
            b'w' | b'W' => {
                if eq_ci(&s[i..], b"warn") {
                    return Level::Warn;
                }
            }
            b'i' | b'I' => {
                if eq_ci(&s[i..], b"info") {
                    return Level::Info;
                }
            }
            b'n' | b'N' => {
                if eq_ci(&s[i..], b"notice") {
                    return Level::Info;
                }
            }
            b'd' | b'D' => {
                if eq_ci(&s[i..], b"debug") {
                    return Level::Debug;
                }
            }
            b't' | b'T' => {
                if eq_ci(&s[i..], b"trace") {
                    return Level::Trace;
                }
            }
            b'v' | b'V' => {
                if eq_ci(&s[i..], b"verbose") {
                    return Level::Trace;
                }
            }
            _ => {}
        }
        i += 1;
    }
    Level::Unknown
}

/// Per-level line counters used by the index pass and the filter chips.
#[derive(Clone, Copy, Debug, Default)]
pub struct Counts(pub [u64; COUNT]);

impl Counts {
    pub fn get(&self, l: Level) -> u64 {
        self.0[l.idx()]
    }

    pub fn add(&mut self, l: Level) {
        self.0[l.idx()] += 1;
    }

    pub fn sub(&mut self, l: Level) {
        let c = &mut self.0[l.idx()];
        *c = c.saturating_sub(1);
    }

    pub fn total(&self) -> u64 {
        self.0.iter().sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_common_formats() {
        assert_eq!(
            classify(b"2024-05-12T08:31:07Z ERROR db - boom"),
            Level::Error
        );
        assert_eq!(
            classify(b"2024-05-12T08:31:07Z  WARN db - slow"),
            Level::Warn
        );
        assert_eq!(classify(b"2024-05-12T08:31:07Z  INFO db - ok"), Level::Info);
        assert_eq!(classify(b"[12:00:00] [DEBUG] x"), Level::Debug);
        assert_eq!(classify(b"TRACE fine"), Level::Trace);
        assert_eq!(classify(b"FATAL: nope"), Level::Error);
        assert_eq!(
            classify(b"May 12 08:31:07 host prog[1]: notice"),
            Level::Info
        );
        assert_eq!(classify(br#"{"level":"error","msg":"x"}"#), Level::Error);
        assert_eq!(classify(b"plain line"), Level::Unknown);
    }

    #[test]
    fn error_wins_over_later_keywords() {
        // whichever comes first wins, so a DEBUG line mentioning 'error' later
        // in its prefix must still be Debug.
        assert_eq!(classify(b"DEBUG handling error path"), Level::Debug);
    }

    #[test]
    fn only_prefix_is_scanned() {
        let mut line = b"INFO ".to_vec();
        line.extend(std::iter::repeat(b'x').take(SCAN_LIMIT + 20));
        line.extend_from_slice(b" ERROR");
        assert_eq!(classify(&line), Level::Info);
    }

    #[test]
    fn counts_track_levels() {
        let mut c = Counts::default();
        for l in [Level::Error, Level::Error, Level::Warn, Level::Info] {
            c.add(l);
        }
        assert_eq!(c.get(Level::Error), 2);
        assert_eq!(c.get(Level::Warn), 1);
        assert_eq!(c.get(Level::Debug), 0);
        assert_eq!(c.total(), 4);
        c.sub(Level::Error);
        assert_eq!(c.get(Level::Error), 1);
    }
}
