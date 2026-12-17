//! Index correctness: line numbering, CRLF, missing final newline, empty
//! files, huge single lines and block-boundary resolution.

use std::path::PathBuf;
use std::sync::Mutex;

use logsight::file::{self, Encoding, LineIndex, Source};
use logsight::levels::Level;

fn temp_file(name: &str, bytes: &[u8]) -> PathBuf {
    let dir = std::env::temp_dir().join("logsight-tests");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

fn index(bytes: &[u8], name: &str) -> (Source, LineIndex, PathBuf) {
    let path = temp_file(name, bytes);
    let src = Source::open(&path).unwrap();
    let m = Mutex::new(LineIndex::new());
    file::index_range(&src.data, 0, src.len, src.enc, &m, &|| false);
    let idx = m.into_inner().unwrap();
    (src, idx, path)
}

fn lines_of(bytes: &[u8], name: &str) -> Vec<String> {
    let (src, idx, path) = index(bytes, name);
    let out = (0..idx.total_lines)
        .map(|i| file::line_text(&src.data, &idx, src.enc, i).unwrap())
        .collect();
    drop(src);
    let _ = std::fs::remove_file(path);
    out
}

#[test]
fn plain_lines_and_offsets() {
    let (src, idx, path) = index(b"alpha\nbeta\ngamma\n", "plain.log");
    assert_eq!(idx.total_lines, 3);
    assert_eq!(file::line_range(&src.data, &idx, src.enc, 0), Some((0, 5)));
    assert_eq!(file::line_range(&src.data, &idx, src.enc, 1), Some((6, 10)));
    assert_eq!(
        file::line_range(&src.data, &idx, src.enc, 2),
        Some((11, 16))
    );
    assert_eq!(file::line_range(&src.data, &idx, src.enc, 3), None);
    drop(src);
    let _ = std::fs::remove_file(path);
}

#[test]
fn crlf_keeps_content_without_cr() {
    let (src, idx, path) = index(b"one\r\ntwo\r\n", "crlf.log");
    assert_eq!(idx.total_lines, 2);
    assert_eq!(file::line_range(&src.data, &idx, src.enc, 0), Some((0, 3)));
    assert_eq!(file::line_range(&src.data, &idx, src.enc, 1), Some((5, 8)));
    assert_eq!(file::line_text(&src.data, &idx, src.enc, 1).unwrap(), "two");
    drop(src);
    let _ = std::fs::remove_file(path);
}

#[test]
fn final_line_without_newline_counts() {
    let out = lines_of(b"a\nb\nc", "noeol.log");
    assert_eq!(out, vec!["a", "b", "c"]);
}

#[test]
fn empty_file_has_zero_lines() {
    let (src, idx, path) = index(b"", "empty.log");
    assert_eq!(idx.total_lines, 0);
    assert_eq!(src.len, 0);
    assert_eq!(file::line_range(&src.data, &idx, Encoding::Utf8, 0), None);
    drop(src);
    let _ = std::fs::remove_file(path);
}

#[test]
fn huge_single_line_and_many_blocks() {
    let mut bytes = vec![b'z'; 2 * 1024 * 1024];
    bytes.push(b'\n');
    for i in 0..500 {
        bytes.extend_from_slice(format!("tail-{i}\n").as_bytes());
    }
    let (src, idx, path) = index(&bytes, "huge.log");
    assert_eq!(idx.total_lines, 501);
    assert_eq!(
        file::line_range(&src.data, &idx, src.enc, 0).unwrap().1,
        2 * 1024 * 1024
    );
    assert_eq!(
        file::line_text(&src.data, &idx, src.enc, 1).unwrap(),
        "tail-0"
    );
    assert_eq!(
        file::line_text(&src.data, &idx, src.enc, 500).unwrap(),
        "tail-499"
    );
    // sparse index: one offset per 64 lines
    assert_eq!(idx.starts.len(), (501 + 63) / 64);
    drop(src);
    let _ = std::fs::remove_file(path);
}

#[test]
fn block_boundaries_resolve_exactly() {
    // 130 lines -> blocks at 0, 64, 128
    let mut s = String::new();
    for i in 0..130 {
        s.push_str(&format!("line-{i}\n"));
    }
    let out = lines_of(s.as_bytes(), "blocks.log");
    assert_eq!(out.len(), 130);
    for (i, l) in out.iter().enumerate() {
        assert_eq!(l, &format!("line-{i}"));
    }
}

#[test]
fn blank_lines_between_records() {
    let out = lines_of(b"a\n\n\nb\n", "blank.log");
    assert_eq!(out, vec!["a", "", "", "b"]);
}

#[test]
fn levels_are_counted_during_indexing() {
    let (_, idx, path) = index(
        b"INFO start\nERROR boom\nWARN slow\nDEBUG detail\nTRACE tick\nplain\n",
        "levels.log",
    );
    assert_eq!(idx.total_lines, 6);
    assert_eq!(idx.counts.get(logsight::levels::Level::Info), 1);
    assert_eq!(idx.counts.get(logsight::levels::Level::Error), 1);
    assert_eq!(idx.counts.get(logsight::levels::Level::Warn), 1);
    assert_eq!(idx.counts.get(logsight::levels::Level::Debug), 1);
    assert_eq!(idx.counts.get(logsight::levels::Level::Trace), 1);
    assert_eq!(idx.counts.get(logsight::levels::Level::Unknown), 1);
    assert_eq!(idx.counts.total(), 6);
    let _ = std::fs::remove_file(path);
}

#[test]
fn partial_index_is_readable() {
    let path = temp_file("partial.log", b"aa\nbb\ncc\ndd\n");
    let src = Source::open(&path).unwrap();
    let m = Mutex::new(LineIndex::new());
    // index only the first 6 bytes ("aa\nbb\n")
    file::index_range(&src.data, 0, 6, src.enc, &m, &|| false);
    let idx = m.into_inner().unwrap();
    assert_eq!(idx.total_lines, 2);
    assert_eq!(file::line_text(&src.data, &idx, src.enc, 1).unwrap(), "bb");
    assert_eq!(file::line_text(&src.data, &idx, src.enc, 2), None);
    drop(src);
    let _ = std::fs::remove_file(path);
}

#[test]
fn block_offsets_stay_aligned_across_publish_boundaries() {
    // >1 MB forces the indexer to publish progress mid-scan; the 64-line block
    // alignment must survive that (regression test for a misaligned-starts bug
    // that silently showed the wrong line contents).
    let mut s = String::with_capacity(3_000_000);
    let n = 200_000usize;
    for i in 0..n {
        s.push_str(&format!("line-{i:06}\n"));
    }
    assert!(
        s.len() > 2 * 1024 * 1024,
        "needs to cross several publishes"
    );
    let (src, idx, path) = index(s.as_bytes(), "big-blocks.log");
    assert_eq!(idx.total_lines, n);
    for i in [0usize, 63, 64, 65, 65_535, 65_536, 131_072, 199_999] {
        assert_eq!(
            file::line_text(&src.data, &idx, src.enc, i).unwrap(),
            format!("line-{i:06}"),
            "wrong content at line {i}"
        );
    }
    drop(src);
    let _ = std::fs::remove_file(path);
}

#[test]
fn max_line_len_is_the_longest_line_in_bytes() {
    let longest = "w".repeat(500);
    let body = format!("{}\n{}\n{}\n", "a".repeat(40), longest, "c");
    let (src, idx, path) = index(body.as_bytes(), "maxlen.log");
    assert_eq!(idx.max_line_len, 500, "longest line, terminator excluded");
    drop(src);
    let _ = std::fs::remove_file(path);
}

#[test]
fn max_line_len_counts_a_trailing_line_without_newline() {
    let (src, idx, path) = index(b"12345\n1234567890", "maxlen-partial.log");
    assert_eq!(idx.total_lines, 2);
    assert_eq!(idx.max_line_len, 10);
    drop(src);
    let _ = std::fs::remove_file(path);
}

#[test]
fn max_line_len_grows_with_the_index_and_survives_publishes() {
    // Crosses the 1 MB publish boundary; the value must be published too, not
    // only kept in the scanner's local state.
    let mut s = String::with_capacity(2 * 1024 * 1024);
    let mut longest = 0usize;
    for i in 0..60_000usize {
        let pad = i % 700;
        let line = format!("line-{i:06}-{}", "p".repeat(pad));
        longest = longest.max(line.len());
        s.push_str(&line);
        s.push('\n');
    }
    assert!(s.len() > 1024 * 1024, "needs to cross a publish boundary");
    let (src, idx, path) = index(s.as_bytes(), "maxlen-big.log");
    assert_eq!(idx.max_line_len, longest);
    drop(src);
    let _ = std::fs::remove_file(path);
}

#[test]
fn per_block_level_counts_follow_the_blocks() {
    // 64 ERROR lines (block 0), 64 WARN lines (block 1), then 10 INFO lines
    // that only fill part of block 2.
    let mut body = String::new();
    for _ in 0..64 {
        body.push_str("ERROR boom\n");
    }
    for _ in 0..64 {
        body.push_str("WARN slow\n");
    }
    for _ in 0..10 {
        body.push_str("INFO ok\n");
    }
    let (src, idx, path) = index(body.as_bytes(), "block-levels.log");
    assert_eq!(idx.total_lines, 138);
    // Only complete blocks are published; the filling one is `block_tail`.
    assert_eq!(idx.block_levels.len(), 2);
    assert_eq!(idx.block_levels[0].error, 64);
    assert_eq!(idx.block_levels[0].warn, 0);
    assert_eq!(idx.block_levels[1].warn, 64);
    assert_eq!(idx.block_levels[1].error, 0);
    assert_eq!(idx.block_tail.info, 10);
    // ... and they add up to the totals the chips and the filter bar show.
    let per_block: u64 =
        idx.block_levels.iter().map(|b| b.error as u64).sum::<u64>() + idx.block_tail.error as u64;
    assert_eq!(per_block, idx.counts.get(Level::Error));
    drop(src);
    let _ = std::fs::remove_file(path);
}

#[test]
fn block_counts_survive_a_grow_across_a_block_boundary() {
    // Stop in the middle of a block, then grow: the block that was filling must
    // continue where it left off instead of being counted twice or dropped.
    let path = temp_file("block-grow.log", b"ERROR a\nWARN b\nERROR c\n");
    let mut src = Source::open(&path).unwrap();
    let m = Mutex::new(LineIndex::new());
    file::index_range(&src.data, 0, src.len, src.enc, &m, &|| false);
    {
        let g = m.lock().unwrap();
        assert_eq!(g.total_lines, 3);
        assert_eq!(g.block_levels.len(), 0, "no block is complete yet");
        assert_eq!(g.block_tail.error, 2);
        assert_eq!(g.block_tail.warn, 1);
    }
    // Grow past the first block boundary (64 lines) in one write.
    {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        let mut rest = String::new();
        for i in 3..200 {
            rest.push_str(if i % 2 == 0 { "ERROR x\n" } else { "INFO  x\n" });
        }
        f.write_all(rest.as_bytes()).unwrap();
    }
    assert_eq!(src.refresh().unwrap(), file::Refresh::Grew);
    // Continue exactly where the index stopped (the real indexer does the same
    // through `LineIndex::scanned`).
    let scanned = m.lock().unwrap().scanned;
    file::index_range(&src.data, scanned, src.len, src.enc, &m, &|| false);
    let g = m.lock().unwrap();
    assert_eq!(g.total_lines, 200);
    assert_eq!(g.block_levels.len(), 3, "200 lines = 3 complete blocks");
    // Block 0 is lines 0..64: two ERROR and one WARN from the first write, then
    // 61 grown lines numbered 3..64, ERROR on the even ones (30 of them).
    assert_eq!(g.block_levels[0].error, 32);
    assert_eq!(g.block_levels[0].warn, 1);
    assert_eq!(g.block_levels[0].info, 31);
    assert_eq!(g.block_tail.error + g.block_tail.info, 8, "lines 192..200");
    // Whatever landed in the blocks adds up to the totals the chips show.
    let errors: u64 =
        g.block_levels.iter().map(|b| b.error as u64).sum::<u64>() + g.block_tail.error as u64;
    assert_eq!(errors, g.counts.get(Level::Error));
    assert_eq!(errors, 100);
    drop(g);
    drop(src);
    let _ = std::fs::remove_file(path);
}
