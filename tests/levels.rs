//! Level keyword classification and counting.

use logsight::levels::{self, Counts, Level};

#[test]
fn all_keywords() {
    let cases: &[(&str, Level)] = &[
        ("ERROR boom", Level::Error),
        ("error boom", Level::Error),
        ("FATAL nope", Level::Error),
        ("CRITICAL disk", Level::Error),
        ("SEVERE ouch", Level::Error),
        ("WARN slow", Level::Warn),
        ("warning slow", Level::Warn),
        ("INFO ok", Level::Info),
        ("notice ok", Level::Info),
        ("DEBUG detail", Level::Debug),
        ("TRACE tick", Level::Trace),
        ("VERBOSE tick", Level::Trace),
        ("nothing to see", Level::Unknown),
        ("", Level::Unknown),
    ];
    for (line, want) in cases {
        assert_eq!(levels::classify(line.as_bytes()), *want, "line {line:?}");
    }
}

#[test]
fn realistic_formats() {
    let cases: &[(&str, Level)] = &[
        (
            "May 12 08:31:07 host kernel: ERROR out of memory",
            Level::Error,
        ),
        ("12:00:00.123 [main] INFO  c.e.App - started", Level::Info),
        (r#"{"level":"warning","msg":"slow"}"#, Level::Warn),
        (
            r#"{"time":"2024-05-12T00:00:00Z","lvl":"debug","m":"x"}"#,
            Level::Debug,
        ),
        ("java.lang.RuntimeException: FATAL, aborting", Level::Error),
        ("posix_spawn: info about child", Level::Info),
    ];
    for (line, want) in cases {
        assert_eq!(levels::classify(line.as_bytes()), *want, "line {line:?}");
    }
}

#[test]
fn keyword_after_prefix_limit_is_ignored() {
    let mut s = String::from("INFO ");
    s.push_str(&"x".repeat(levels::SCAN_LIMIT));
    s.push_str(" ERROR");
    assert_eq!(levels::classify(s.as_bytes()), Level::Info);
}

#[test]
fn first_keyword_wins() {
    assert_eq!(levels::classify(b"DEBUG retry after error"), Level::Debug);
    assert_eq!(levels::classify(b"WARN info mismatch"), Level::Warn);
}

#[test]
fn counts_and_labels() {
    let mut c = Counts::default();
    for l in [Level::Error, Level::Error, Level::Info, Level::Unknown] {
        c.add(l);
    }
    assert_eq!(c.get(Level::Error), 2);
    assert_eq!(c.get(Level::Info), 1);
    assert_eq!(c.get(Level::Unknown), 1);
    assert_eq!(c.total(), 4);
    c.sub(Level::Error);
    assert_eq!(c.get(Level::Error), 1);
    assert_eq!(Level::Error.label(), "ERROR");
    assert_eq!(Level::Unknown.label(), "OTHER");
    for (i, l) in levels::ALL.iter().enumerate() {
        assert_eq!(l.idx(), i);
        assert_eq!(Level::from_idx(i), *l);
    }
    assert!(Level::Error.is_known());
    assert!(!Level::Unknown.is_known());
}
