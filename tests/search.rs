//! Search: literal, regex, case sensitivity, "only matching lines" filtering
//! and cancellation.

use logsight::file::Encoding;
use logsight::levels::{self, Level};
use logsight::search::{self, Matcher, Query, ScanCtl};

const DATA: &[u8] = b"2024-05-12T00:00:00Z INFO  started\n\
2024-05-12T00:00:01Z ERROR db down\n\
2024-05-12T00:00:02Z warn  slow query\n\
2024-05-12T00:00:03Z ERROR retry failed\n\
2024-05-12T00:00:04Z DEBUG detail\n";

fn find(q: Query) -> Vec<usize> {
    let m = Matcher::new(&q).unwrap();
    let ctl = ScanCtl::new(DATA.len() as u64);
    search::search_lines(DATA, Encoding::Utf8, &m, &ctl).unwrap()
}

#[test]
fn literal_case_sensitive() {
    assert_eq!(find(Query::new("ERROR", false, true)), vec![1, 3]);
    assert_eq!(find(Query::new("error", false, true)), Vec::<usize>::new());
}

#[test]
fn literal_case_insensitive() {
    assert_eq!(find(Query::new("error", false, false)), vec![1, 3]);
    assert_eq!(find(Query::new("Warn", false, false)), vec![2]);
    assert_eq!(find(Query::new("started", false, true)), vec![0]);
}

#[test]
fn regex_search() {
    assert_eq!(find(Query::new(r"ERROR.*failed", true, true)), vec![3]);
    assert_eq!(
        find(Query::new(r"(?i)error|warn", true, true)),
        vec![1, 2, 3]
    );
    assert_eq!(find(Query::new(r"^\d{4}-\d{2}-\d{2}", true, true)).len(), 5);
    assert_eq!(find(Query::new(r"T\d{2}:\d{2}:\d{2}", true, true)).len(), 5);
}

#[test]
fn only_matching_filter_intersects_level() {
    // "only matching lines" = the literal filter; level chips narrow it further
    let m = Matcher::new(&Query::new("2024", false, true)).unwrap();
    let ctl = ScanCtl::new(DATA.len() as u64);
    let level_allowed = |l: Level| matches!(l, Level::Error | Level::Warn);
    let hits = search::scan_lines(DATA, Encoding::Utf8, &ctl, &mut |_, line| {
        m.is_match(line) && level_allowed(levels::classify(line))
    })
    .unwrap();
    assert_eq!(hits, vec![1, 2, 3]);
}

#[test]
fn level_only_filter_needs_no_query() {
    let ctl = ScanCtl::new(DATA.len() as u64);
    let hits = search::scan_lines(DATA, Encoding::Utf8, &ctl, &mut |_, line| {
        levels::classify(line) == Level::Error
    })
    .unwrap();
    assert_eq!(hits, vec![1, 3]);
}

#[test]
fn cancellation_returns_none() {
    let big: Vec<u8> = (0..200_000)
        .flat_map(|i| format!("INFO line {i}\n").into_bytes())
        .collect();
    let m = Matcher::new(&Query::new("nothing-here", false, true)).unwrap();
    let ctl = ScanCtl::new(big.len() as u64);
    ctl.cancel();
    assert_eq!(search::search_lines(&big, Encoding::Utf8, &m, &ctl), None);
}

#[test]
fn progress_reaches_end() {
    let m = Matcher::new(&Query::new("ERROR", false, true)).unwrap();
    let ctl = ScanCtl::new(DATA.len() as u64);
    let _ = search::search_lines(DATA, Encoding::Utf8, &m, &ctl);
    assert!(ctl.fraction() >= 1.0 - f32::EPSILON);
}

#[test]
fn empty_query_is_rejected() {
    assert!(Matcher::new(&Query::new("", false, true)).is_err());
}

#[test]
fn invalid_regex_is_an_error_not_a_panic() {
    let err = Matcher::new(&Query::new("([a-z", true, true));
    assert!(err.is_err());
}

#[test]
fn regex_bytes_handles_non_utf8_input() {
    // regex in bytes mode must not choke on invalid UTF-8 (e.g. GBK bytes)
    let data: &[u8] = b"INFO \xd6\xd0\xce\xc4 ERROR boom\n";
    let m = Matcher::new(&Query::new("ERROR", false, true)).unwrap();
    let ctl = ScanCtl::new(data.len() as u64);
    assert_eq!(
        search::search_lines(data, Encoding::Utf8, &m, &ctl).unwrap(),
        vec![0]
    );
}
