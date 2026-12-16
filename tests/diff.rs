//! Log diff: the pure line-level comparison, its limits, and the mapping from
//! hunks to side-by-side rows.
//!
//! Everything here runs without egui: hashes in, hunks and rows out.

use logsight::diff::{self, Diff, Hunk, RowKind, Stats};
use logsight::file::Encoding;

fn hashes(lines: &[&str]) -> Vec<u64> {
    lines
        .iter()
        .map(|l| diff::hash_line(l.as_bytes()))
        .collect()
}

fn diff_of(a: &[&str], b: &[&str]) -> Diff {
    diff::diff_hashes(&hashes(a), &hashes(b))
}

/// Every line of both files is accounted for exactly once, in order, and no two
/// neighbouring hunks are both Equal (they would have been coalesced).
fn assert_well_formed(d: &Diff, a_len: usize, b_len: usize) {
    let (mut a, mut b) = (0usize, 0usize);
    let mut prev_equal = false;
    for h in &d.hunks {
        let (al, bl) = match *h {
            Hunk::Equal { a: sa, b: sb, len } => {
                assert_eq!((sa, sb), (a, b), "Equal starts at the running position");
                (len, len)
            }
            Hunk::Delete { a: sa, len } => {
                assert_eq!(sa, a, "Delete starts at the running a position");
                (len, 0)
            }
            Hunk::Insert { b: sb, len } => {
                assert_eq!(sb, b, "Insert starts at the running b position");
                (0, len)
            }
            Hunk::Replace {
                a: sa,
                b: sb,
                del,
                ins,
            } => {
                assert_eq!((sa, sb), (a, b), "Replace starts at the running position");
                assert!(del > 0 && ins > 0, "Replace has lines on both sides");
                (del, ins)
            }
        };
        assert!(
            !(matches!(h, Hunk::Equal { .. }) && prev_equal),
            "adjacent Equal hunks must be coalesced: {h:?}"
        );
        prev_equal = matches!(h, Hunk::Equal { .. });
        a += al;
        b += bl;
    }
    assert_eq!(a, a_len, "hunks cover every line of a");
    assert_eq!(b, b_len, "hunks cover every line of b");

    let s = d.stats;
    let added: usize = d
        .hunks
        .iter()
        .map(|h| match *h {
            Hunk::Insert { len, .. } => len,
            Hunk::Replace { ins, .. } => ins,
            _ => 0,
        })
        .sum();
    let removed: usize = d
        .hunks
        .iter()
        .map(|h| match *h {
            Hunk::Delete { len, .. } => len,
            Hunk::Replace { del, .. } => del,
            _ => 0,
        })
        .sum();
    let equal: usize = d
        .hunks
        .iter()
        .map(|h| match *h {
            Hunk::Equal { len, .. } => len,
            _ => 0,
        })
        .sum();
    assert_eq!(
        s,
        Stats {
            added,
            removed,
            equal
        },
        "stats are derived from the hunks"
    );
}

#[test]
fn identical_files_are_one_equal_hunk() {
    let d = diff_of(&["a", "b", "c"], &["a", "b", "c"]);
    assert_eq!(d.hunks, vec![Hunk::Equal { a: 0, b: 0, len: 3 }]);
    assert_eq!(
        d.stats,
        Stats {
            added: 0,
            removed: 0,
            equal: 3
        }
    );
    assert!(!d.degraded);
    assert_well_formed(&d, 3, 3);
}

#[test]
fn pure_insertion() {
    let d = diff_of(&["a", "b"], &["a", "x", "y", "b"]);
    assert_eq!(
        d.hunks,
        vec![
            Hunk::Equal { a: 0, b: 0, len: 1 },
            Hunk::Insert { b: 1, len: 2 },
            Hunk::Equal { a: 1, b: 3, len: 1 },
        ]
    );
    assert_eq!(
        d.stats,
        Stats {
            added: 2,
            removed: 0,
            equal: 2
        }
    );
    assert_well_formed(&d, 2, 4);
}

#[test]
fn pure_deletion() {
    let d = diff_of(&["a", "x", "y", "b"], &["a", "b"]);
    assert_eq!(
        d.hunks,
        vec![
            Hunk::Equal { a: 0, b: 0, len: 1 },
            Hunk::Delete { a: 1, len: 2 },
            Hunk::Equal { a: 3, b: 1, len: 1 },
        ]
    );
    assert_eq!(
        d.stats,
        Stats {
            added: 0,
            removed: 2,
            equal: 2
        }
    );
    assert_well_formed(&d, 4, 2);
}

#[test]
fn single_line_replacement_is_a_replace_hunk() {
    let d = diff_of(&["a", "b", "c"], &["a", "B", "c"]);
    assert_eq!(
        d.hunks,
        vec![
            Hunk::Equal { a: 0, b: 0, len: 1 },
            Hunk::Replace {
                a: 1,
                b: 1,
                del: 1,
                ins: 1
            },
            Hunk::Equal { a: 2, b: 2, len: 1 },
        ]
    );
    assert_eq!(
        d.stats,
        Stats {
            added: 1,
            removed: 1,
            equal: 2
        }
    );
    assert_well_formed(&d, 3, 3);
}

#[test]
fn replace_with_different_line_counts() {
    let d = diff_of(&["a", "x", "y", "z", "b"], &["a", "Q", "b"]);
    assert_eq!(
        d.hunks,
        vec![
            Hunk::Equal { a: 0, b: 0, len: 1 },
            Hunk::Replace {
                a: 1,
                b: 1,
                del: 3,
                ins: 1
            },
            Hunk::Equal { a: 4, b: 2, len: 1 },
        ]
    );
    assert_well_formed(&d, 5, 3);
}

#[test]
fn append_and_truncate_need_no_myers_search() {
    let d = diff_of(&["a", "b"], &["a", "b", "c", "d"]);
    assert_eq!(
        d.hunks,
        vec![
            Hunk::Equal { a: 0, b: 0, len: 2 },
            Hunk::Insert { b: 2, len: 2 },
        ]
    );
    assert!(!d.degraded);
    assert_well_formed(&d, 2, 4);

    let d = diff_of(&["a", "b", "c", "d"], &["a", "b"]);
    assert_eq!(
        d.hunks,
        vec![
            Hunk::Equal { a: 0, b: 0, len: 2 },
            Hunk::Delete { a: 2, len: 2 },
        ]
    );
    assert!(!d.degraded);
    assert_well_formed(&d, 4, 2);
}

#[test]
fn empty_files() {
    let d = diff_of(&[], &[]);
    assert!(d.hunks.is_empty());
    assert_eq!(d.stats, Stats::default());
    assert!(!d.degraded);

    let d = diff_of(&[], &["a", "b"]);
    assert_eq!(d.hunks, vec![Hunk::Insert { b: 0, len: 2 }]);
    assert_eq!(
        d.stats,
        Stats {
            added: 2,
            removed: 0,
            equal: 0
        }
    );
    assert_well_formed(&d, 0, 2);

    let d = diff_of(&["a", "b"], &[]);
    assert_eq!(d.hunks, vec![Hunk::Delete { a: 0, len: 2 }]);
    assert_well_formed(&d, 2, 0);

    // one blank line against nothing is still a change
    let d = diff_of(&[""], &[]);
    assert_eq!(d.hunks, vec![Hunk::Delete { a: 0, len: 1 }]);
}

#[test]
fn common_prefix_and_suffix_are_trimmed_into_single_equal_hunks() {
    let a: Vec<String> = (0..2000).map(|i| format!("line {i}")).collect();
    let mut b = a.clone();
    b[1000] = "CHANGED".to_string();
    let ar: Vec<&str> = a.iter().map(|s| s.as_str()).collect();
    let br: Vec<&str> = b.iter().map(|s| s.as_str()).collect();

    let d = diff_of(&ar, &br);
    assert_eq!(
        d.hunks,
        vec![
            Hunk::Equal {
                a: 0,
                b: 0,
                len: 1000
            },
            Hunk::Replace {
                a: 1000,
                b: 1000,
                del: 1,
                ins: 1
            },
            Hunk::Equal {
                a: 1001,
                b: 1001,
                len: 999
            },
        ],
        "the shared prefix and suffix collapse into one Equal hunk each"
    );
    assert!(!d.degraded);
    assert_well_formed(&d, 2000, 2000);
}

#[test]
fn separate_changes_become_separate_hunks() {
    let a = ["1", "2", "3", "4", "5", "6", "7", "8"];
    let b = ["1", "X", "3", "4", "5", "6", "Y", "8"];
    let d = diff_of(&a, &b);
    assert_eq!(
        d.hunks,
        vec![
            Hunk::Equal { a: 0, b: 0, len: 1 },
            Hunk::Replace {
                a: 1,
                b: 1,
                del: 1,
                ins: 1
            },
            Hunk::Equal { a: 2, b: 2, len: 4 },
            Hunk::Replace {
                a: 6,
                b: 6,
                del: 1,
                ins: 1
            },
            Hunk::Equal { a: 7, b: 7, len: 1 },
        ]
    );
    let changes: Vec<&Hunk> = d.hunks.iter().filter(|h| h.is_change()).collect();
    assert_eq!(changes.len(), 2);
    assert_well_formed(&d, 8, 8);
}

#[test]
fn repeated_lines_still_yield_a_minimal_script() {
    // Ambiguous matches: "b" appears twice in b, both alignments are valid.
    let d = diff_of(&["a", "b", "c", "b", "d"], &["a", "b", "d"]);
    assert_eq!(d.stats.added, 0);
    assert_eq!(d.stats.removed, 2);
    assert_eq!(d.stats.equal, 3);
    assert_well_formed(&d, 5, 3);

    let d = diff_of(&["a", "b", "c"], &["a", "c", "b", "c"]);
    assert_well_formed(&d, 3, 4);
    // common prefix "a" and suffix "b","c" are trimmed before Myers runs
    assert_eq!(
        d.hunks,
        vec![
            Hunk::Equal { a: 0, b: 0, len: 1 },
            Hunk::Insert { b: 1, len: 1 },
            Hunk::Equal { a: 1, b: 2, len: 2 },
        ]
    );
}

#[test]
fn hash_line_is_stable_and_sensitive() {
    assert_eq!(diff::hash_line(b"hello"), diff::hash_line(b"hello"));
    assert_ne!(diff::hash_line(b""), diff::hash_line(b"a"));
    assert_ne!(diff::hash_line(b"a"), diff::hash_line(b"b"));
    assert_ne!(diff::hash_line(b"abc"), diff::hash_line(b"acb"));
    assert_ne!(diff::hash_line(b"ab"), diff::hash_line(b"a\0b"));
    assert_ne!(diff::hash_line(b"a"), diff::hash_line(b"aa"));

    // differences past the 8-byte chunk boundary are seen too
    let long_a = vec![b'x'; 5000];
    let mut long_b = long_a.clone();
    long_b[4999] = b'y';
    assert_ne!(diff::hash_line(&long_a), diff::hash_line(&long_b));
    let long_c = vec![b'x'; 5001];
    assert_ne!(diff::hash_line(&long_a), diff::hash_line(&long_c));
}

#[test]
fn exceeding_the_edit_limit_degrades_to_one_replace_block() {
    // 500 lines against 500 unrelated lines: the edit distance would be 1000,
    // far past the 4 Myers is allowed to explore here.
    let a: Vec<u64> = (0..500)
        .map(|i| diff::hash_line(format!("a{i}").as_bytes()))
        .collect();
    let b: Vec<u64> = (0..500)
        .map(|i| diff::hash_line(format!("b{i}").as_bytes()))
        .collect();
    let d = diff::diff_hashes_limited(&a, &b, 4);
    assert!(d.degraded, "the cap must be reported, not hidden");
    assert_eq!(
        d.hunks,
        vec![Hunk::Replace {
            a: 0,
            b: 0,
            del: 500,
            ins: 500
        }]
    );
    assert_eq!(
        d.stats,
        Stats {
            added: 500,
            removed: 500,
            equal: 0
        }
    );
    assert_well_formed(&d, 500, 500);
}

#[test]
fn degrade_keeps_the_trimmed_prefix_and_suffix() {
    let prefix: Vec<u64> = (0..100)
        .map(|i| diff::hash_line(format!("p{i}").as_bytes()))
        .collect();
    let suffix: Vec<u64> = (0..100)
        .map(|i| diff::hash_line(format!("s{i}").as_bytes()))
        .collect();
    let mid_a: Vec<u64> = (0..300)
        .map(|i| diff::hash_line(format!("a{i}").as_bytes()))
        .collect();
    let mid_b: Vec<u64> = (0..400)
        .map(|i| diff::hash_line(format!("b{i}").as_bytes()))
        .collect();
    let mut a = prefix.clone();
    a.extend_from_slice(&mid_a);
    a.extend_from_slice(&suffix);
    let mut b = prefix.clone();
    b.extend_from_slice(&mid_b);
    b.extend_from_slice(&suffix);

    let d = diff::diff_hashes_limited(&a, &b, 2);
    assert!(d.degraded);
    assert_eq!(
        d.hunks,
        vec![
            Hunk::Equal {
                a: 0,
                b: 0,
                len: 100
            },
            Hunk::Replace {
                a: 100,
                b: 100,
                del: 300,
                ins: 400
            },
            Hunk::Equal {
                a: 400,
                b: 500,
                len: 100
            },
        ]
    );
    assert_well_formed(&d, a.len(), b.len());
}

#[test]
fn large_mostly_equal_inputs_are_fast_and_exact() {
    // 100 000 lines, three edits: what the hash + trim + Myers path is for.
    let n = 100_000usize;
    let a: Vec<u64> = (0..n)
        .map(|i| diff::hash_line(format!("line {i}").as_bytes()))
        .collect();
    let mut b = a.clone();
    b.insert(20_000, diff::hash_line(b"inserted 1"));
    b.insert(20_001, diff::hash_line(b"inserted 2"));
    b[70_000] = diff::hash_line(b"changed");
    b.remove(90_000);
    b.push(diff::hash_line(b"appended"));

    let t = std::time::Instant::now();
    let d = diff::diff_hashes(&a, &b);
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    assert!(!d.degraded, "100k lines with 5 edits must not degrade");
    assert_eq!(d.stats.added, 4, "2 inserted + 1 changed + 1 appended");
    assert_eq!(d.stats.removed, 2, "1 changed + 1 removed");
    assert_eq!(d.stats.equal, n - 2);
    assert_well_formed(&d, a.len(), b.len());
    assert!(ms < 3000.0, "took {ms:.0} ms");
}

#[test]
fn wholly_different_large_inputs_degrade_quickly() {
    let n = 80_000usize;
    let a: Vec<u64> = (0..n)
        .map(|i| diff::hash_line(format!("a{i}").as_bytes()))
        .collect();
    let b: Vec<u64> = (0..n)
        .map(|i| diff::hash_line(format!("b{i}").as_bytes()))
        .collect();
    let t = std::time::Instant::now();
    let d = diff::diff_hashes(&a, &b);
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    assert!(d.degraded);
    assert_eq!(
        d.hunks,
        vec![Hunk::Replace {
            a: 0,
            b: 0,
            del: n,
            ins: n
        }]
    );
    assert_well_formed(&d, n, n);
    assert!(ms < 3000.0, "degrade must stay bounded, took {ms:.0} ms");
}

#[test]
fn scan_lines_splits_like_the_viewer_and_hashes_decoded_text() {
    let (starts, hashes) = diff::scan_lines(b"a\nb\nc\n", Encoding::Utf8);
    assert_eq!(starts, vec![0, 2, 4]);
    assert_eq!(hashes.len(), 3);
    assert_eq!(hashes[0], diff::hash_line(b"a"));

    // no trailing newline: same three lines
    let (starts2, hashes2) = diff::scan_lines(b"a\nb\nc", Encoding::Utf8);
    assert_eq!(starts2, starts);
    assert_eq!(hashes2, hashes);

    // CRLF: the CR is not part of the line
    let (starts3, hashes3) = diff::scan_lines(b"a\r\nb\r\nc\r\n", Encoding::Utf8);
    assert_eq!(starts3, vec![0, 3, 6]);
    assert_eq!(hashes3, hashes);

    // blank lines are lines of their own
    let (starts4, hashes4) = diff::scan_lines(b"a\n\nb\n", Encoding::Utf8);
    assert_eq!(starts4, vec![0, 2, 3]);
    assert_eq!(hashes4[1], diff::hash_line(b""));

    // empty file: no lines at all
    let (starts5, hashes5) = diff::scan_lines(b"", Encoding::Utf8);
    assert!(starts5.is_empty());
    assert!(hashes5.is_empty());
}

#[test]
fn line_bytes_returns_the_content_of_one_line() {
    let data = b"first\r\nsecond\nthird";
    let (starts, _) = diff::scan_lines(data, Encoding::Utf8);
    assert_eq!(
        diff::line_bytes(data, &starts, Encoding::Utf8, 0),
        Some(&b"first"[..])
    );
    assert_eq!(
        diff::line_bytes(data, &starts, Encoding::Utf8, 1),
        Some(&b"second"[..])
    );
    assert_eq!(
        diff::line_bytes(data, &starts, Encoding::Utf8, 2),
        Some(&b"third"[..])
    );
    assert_eq!(diff::line_bytes(data, &starts, Encoding::Utf8, 3), None);
}

#[test]
fn diff_files_compares_text_not_line_endings() {
    let doc = diff::diff_files(
        b"alpha\r\nbeta\r\ngamma\r\n",
        Encoding::Utf8,
        b"alpha\nbeta\ngamma",
        Encoding::Utf8,
    );
    assert_eq!(doc.diff.hunks, vec![Hunk::Equal { a: 0, b: 0, len: 3 }]);
    assert_eq!(
        doc.a_bytes(b"alpha\r\nbeta\r\ngamma\r\n", 1),
        Some(&b"beta"[..])
    );
    assert_eq!(doc.b_bytes(b"alpha\nbeta\ngamma", 2), Some(&b"gamma"[..]));
}

#[test]
fn rows_align_equal_lines_and_pair_replacements() {
    let d = diff_of(&["a", "b", "c", "d"], &["a", "B", "c", "d", "e"]);
    // Equal(1), Replace(1,1), Equal(2), Insert(1)
    let (segs, total) = diff::side_by_side_rows(&d.hunks);
    assert_eq!(total, 5);
    assert_eq!(
        segs,
        vec![
            diff::RowSeg {
                row_start: 0,
                hunk: 0,
                rows: 1
            },
            diff::RowSeg {
                row_start: 1,
                hunk: 1,
                rows: 1
            },
            diff::RowSeg {
                row_start: 2,
                hunk: 2,
                rows: 2
            },
            diff::RowSeg {
                row_start: 4,
                hunk: 3,
                rows: 1
            },
        ]
    );

    let row = |r| diff::row_at(&d.hunks, &segs, r).unwrap();
    assert_eq!(
        row(0),
        diff::Row {
            kind: RowKind::Equal,
            a: Some(0),
            b: Some(0)
        }
    );
    assert_eq!(
        row(1),
        diff::Row {
            kind: RowKind::Replace,
            a: Some(1),
            b: Some(1)
        }
    );
    assert_eq!(
        row(2),
        diff::Row {
            kind: RowKind::Equal,
            a: Some(2),
            b: Some(2)
        }
    );
    assert_eq!(
        row(4),
        diff::Row {
            kind: RowKind::Insert,
            a: None,
            b: Some(4)
        }
    );
    assert!(diff::row_at(&d.hunks, &segs, 5).is_none());
}

#[test]
fn replace_pairs_pad_the_shorter_side_with_blanks() {
    // 1 old line replaced by 3 new ones: one Replace row with both sides, then
    // two Insert rows that only have a right-hand line.
    let d = diff_of(
        &["head", "old", "tail"],
        &["head", "n1", "n2", "n3", "tail"],
    );
    assert_eq!(
        d.hunks,
        vec![
            Hunk::Equal { a: 0, b: 0, len: 1 },
            Hunk::Replace {
                a: 1,
                b: 1,
                del: 1,
                ins: 3
            },
            Hunk::Equal { a: 2, b: 4, len: 1 },
        ]
    );
    let (segs, total) = diff::side_by_side_rows(&d.hunks);
    assert_eq!(total, 5);
    let row = |r| diff::row_at(&d.hunks, &segs, r).unwrap();
    assert_eq!(
        row(1),
        diff::Row {
            kind: RowKind::Replace,
            a: Some(1),
            b: Some(1)
        }
    );
    assert_eq!(
        row(2),
        diff::Row {
            kind: RowKind::Insert,
            a: None,
            b: Some(2)
        }
    );
    assert_eq!(
        row(3),
        diff::Row {
            kind: RowKind::Insert,
            a: None,
            b: Some(3)
        }
    );
    assert_eq!(
        row(4),
        diff::Row {
            kind: RowKind::Equal,
            a: Some(2),
            b: Some(4)
        }
    );

    // and a pure deletion is left-only
    let d = diff_of(&["head", "old", "tail"], &["head", "tail"]);
    let (segs, total) = diff::side_by_side_rows(&d.hunks);
    assert_eq!(total, 3);
    assert_eq!(
        diff::row_at(&d.hunks, &segs, 1).unwrap(),
        diff::Row {
            kind: RowKind::Delete,
            a: Some(1),
            b: None
        }
    );
}

#[test]
fn change_rows_lists_one_start_row_per_difference() {
    let d = diff_of(
        &["1", "2", "3", "4", "5", "6", "7", "8"],
        &["1", "X", "3", "4", "5", "6", "Y", "8"],
    );
    let (segs, total) = diff::side_by_side_rows(&d.hunks);
    assert_eq!(total, 8);
    let changes = diff::change_rows(&d.hunks, &segs);
    assert_eq!(changes, vec![1, 6]);

    // before the first difference: no position yet, so the first F7 lands on it
    assert_eq!(diff::current_change(&changes, 0), None);
    assert_eq!(diff::current_change(&changes, 1), Some(0));
    assert_eq!(diff::current_change(&changes, 5), Some(0));
    assert_eq!(diff::current_change(&changes, 6), Some(1));
    assert_eq!(diff::current_change(&changes, 7), Some(1));
    assert_eq!(diff::current_change(&[], 0), None);
}

#[test]
fn identical_files_have_no_change_rows() {
    let d = diff_of(&["a", "b"], &["a", "b"]);
    let (segs, total) = diff::side_by_side_rows(&d.hunks);
    assert_eq!(total, 2);
    assert!(diff::change_rows(&d.hunks, &segs).is_empty());
    assert_eq!(
        diff::row_at(&d.hunks, &segs, 1).unwrap().kind,
        RowKind::Equal
    );
}

/// Deterministic xorshift: keeps the fuzz-ish test reproducible.
fn next_rand(state: &mut u64) -> u64 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *state = x;
    x
}

#[test]
fn random_edits_always_produce_a_consistent_script_and_row_map() {
    // 300 random small files (repeats, inserts, deletes, in-place edits): every
    // hunk script must reconstruct both files, every Equal must be a real
    // match, and the side-by-side rows must show each line exactly once in
    // order.
    let mut state = 0x1234_5678_9abc_def0u64;
    for case in 0..300 {
        let n = (next_rand(&mut state) % 90) as usize;
        let alphabet = 2 + next_rand(&mut state) % 9;
        let a: Vec<u64> = (0..n).map(|_| next_rand(&mut state) % alphabet).collect();
        let mut b = a.clone();
        let edits = (next_rand(&mut state) % 7) as usize;
        for _ in 0..edits {
            let pos = if b.is_empty() {
                0
            } else {
                (next_rand(&mut state) as usize) % (b.len() + 1)
            };
            match next_rand(&mut state) % 3 {
                0 => b.insert(pos, next_rand(&mut state) % alphabet),
                1 => {
                    if pos < b.len() {
                        b.remove(pos);
                    }
                }
                _ => {
                    if pos < b.len() {
                        b[pos] = alphabet + next_rand(&mut state) % 50;
                    }
                }
            }
        }

        let d = diff::diff_hashes(&a, &b);
        assert_well_formed(&d, a.len(), b.len());
        assert!(!d.degraded, "case {case}: tiny inputs must not degrade");

        // Equal hunks must be true matches, and the script must replay into b.
        let mut replayed: Vec<u64> = Vec::new();
        for h in &d.hunks {
            match *h {
                Hunk::Equal { a: sa, b: sb, len } => {
                    for k in 0..len {
                        assert_eq!(a[sa + k], b[sb + k], "case {case}: Equal is not equal");
                        replayed.push(b[sb + k]);
                    }
                }
                Hunk::Delete { .. } => {}
                Hunk::Insert { b: sb, len } => replayed.extend_from_slice(&b[sb..sb + len]),
                Hunk::Replace { b: sb, ins, .. } => replayed.extend_from_slice(&b[sb..sb + ins]),
            }
        }
        // Replaying equal+insert+replace gives b with the replaced/deleted a-lines
        // still missing, so the check is that every b line shows up exactly once
        // and in order (see the row map check below) — here just size it.
        assert!(replayed.len() <= b.len(), "case {case}");

        let (segs, total) = diff::side_by_side_rows(&d.hunks);
        let mut next_a = 0usize;
        let mut next_b = 0usize;
        for r in 0..total {
            let row = diff::row_at(&d.hunks, &segs, r).expect("row in range");
            match row.kind {
                RowKind::Equal => {
                    assert_eq!(row.a, Some(next_a), "case {case} row {r}: a order");
                    assert_eq!(row.b, Some(next_b), "case {case} row {r}: b order");
                    assert_eq!(
                        a[next_a], b[next_b],
                        "case {case}: equal row is a real match"
                    );
                    next_a += 1;
                    next_b += 1;
                }
                RowKind::Replace => {
                    assert_eq!(row.a, Some(next_a), "case {case} row {r}: a order");
                    assert_eq!(row.b, Some(next_b), "case {case} row {r}: b order");
                    next_a += 1;
                    next_b += 1;
                }
                RowKind::Delete => {
                    assert_eq!(row.a, Some(next_a), "case {case} row {r}: a order");
                    assert_eq!(row.b, None, "case {case} row {r}: delete has no b");
                    next_a += 1;
                }
                RowKind::Insert => {
                    assert_eq!(row.a, None, "case {case} row {r}: insert has no a");
                    assert_eq!(row.b, Some(next_b), "case {case} row {r}: b order");
                    next_b += 1;
                }
            }
        }
        assert_eq!(next_a, a.len(), "case {case}: every a line shown once");
        assert_eq!(next_b, b.len(), "case {case}: every b line shown once");
        assert!(diff::row_at(&d.hunks, &segs, total).is_none());
    }
}
