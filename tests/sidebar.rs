//! The density map, end to end: raw log bytes → index blocks → map buckets →
//! the line a click on a bucket jumps to.
//!
//! The unit tests in `src/sidebar.rs` pin the arithmetic. This drives the same
//! code over a real file through the real indexer, which is the part that can
//! silently misalign: a bucket that points a screen away from its own blocks
//! looks like a plausible map and jumps to the wrong line.

use std::path::PathBuf;
use std::sync::Mutex;

use logsight::file::{self, LineIndex, Source};
use logsight::sidebar;

fn temp(name: &str, bytes: &[u8]) -> PathBuf {
    let dir = std::env::temp_dir().join("logsight-tests");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

fn index(bytes: &[u8], name: &str) -> (Source, LineIndex, PathBuf) {
    let path = temp(name, bytes);
    let src = Source::open(&path).unwrap();
    let m = Mutex::new(LineIndex::new());
    file::index_range(&src.data, 0, src.len, src.enc, &m, &|| false);
    let idx = m.into_inner().unwrap();
    (src, idx, path)
}

#[test]
fn the_map_marks_where_the_errors_are() {
    // 6400 calm lines, then 6400 lines with an ERROR every 8th: the second half
    // of the file is the noisy one, and the map has to say so.
    let mut body = String::new();
    for i in 0..6400 {
        body.push_str(&format!("2024-05-12T08:31:07Z INFO  [main] line {i}\n"));
    }
    for i in 0..6400 {
        let level = if i % 8 == 0 { "ERROR" } else { "INFO " };
        body.push_str(&format!("2024-05-12T08:31:07Z {level} [main] line {i}\n"));
    }
    let (src, idx, path) = index(body.as_bytes(), "map-split.log");
    assert_eq!(idx.total_lines, 12_800);

    let buckets = sidebar::aggregate(&idx.block_levels);
    assert_eq!(buckets.len(), 200, "12800 lines / 64 = 200 blocks");
    assert!(buckets.len() <= sidebar::MAX_BUCKETS);
    let half = buckets.len() / 2;
    assert!(buckets[..half].iter().all(|b| b.error == 0), "calm half");
    assert!(buckets[half..].iter().any(|b| b.error > 0), "noisy half");
    // Errors and INFO never exceed the lines a bucket covers.
    for b in &buckets {
        assert!(b.marked() <= b.lines, "{b:?} covers {} lines", b.lines);
    }

    // The first noisy bucket must point at the first noisy line, not somewhere
    // in the calm half.
    let first_noisy = buckets.iter().position(|b| b.error > 0).unwrap();
    assert_eq!(first_noisy, half);
    let line = sidebar::line_at(
        first_noisy as f32 / buckets.len() as f32,
        idx.total_lines,
        1.0,
    );
    assert_eq!(line, 6400, "bucket {first_noisy} starts at line {line}");

    // And the calm half maps to the calm lines.
    for (i, bucket) in buckets.iter().enumerate().take(half) {
        let line = sidebar::line_at(i as f32 / buckets.len() as f32, idx.total_lines, 1.0);
        assert!(line < 6400, "bucket {i} -> line {line}");
        assert_eq!(bucket.error, 0);
    }

    drop(src);
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_half_indexed_file_maps_only_what_it_has() {
    let mut body = String::new();
    for i in 0..6400 {
        body.push_str(&format!("INFO  line {i}\n"));
    }
    let path = temp("map-partial.log", body.as_bytes());
    let src = Source::open(&path).unwrap();
    let m = Mutex::new(LineIndex::new());
    // Only the first half of the bytes have been scanned, as on a big file the
    // index pass has not finished yet. The map must still be drawable.
    file::index_range(&src.data, 0, src.len / 2, src.enc, &m, &|| false);
    let idx = m.into_inner().unwrap();
    let covered = idx.progress(src.len);
    assert!(covered > 0.4 && covered < 0.6, "covered {covered}");

    let buckets = sidebar::aggregate(&idx.block_levels);
    assert!(!buckets.is_empty());
    assert!(buckets.len() <= sidebar::MAX_BUCKETS);
    // The indexed half is all INFO, so the map is calm but not empty.
    assert!(buckets.iter().all(|b| b.error == 0 && b.warn == 0));
    assert!(buckets.iter().any(|b| b.info > 0));

    // A click anywhere maps inside the lines that exist, and below the indexed
    // part it lands on the last one instead of a line the index has not seen.
    assert_eq!(sidebar::line_at(0.0, idx.total_lines, covered), 0);
    assert!(sidebar::line_at(0.5, idx.total_lines, covered) < idx.total_lines);
    assert_eq!(
        sidebar::line_at(1.0, idx.total_lines, covered),
        idx.total_lines - 1
    );
    assert_eq!(
        sidebar::line_at(0.99, idx.total_lines, covered),
        idx.total_lines - 1,
        "past the indexed part"
    );

    // The viewport marker never points below the indexed range either.
    assert_eq!(
        sidebar::line_fraction(idx.total_lines, idx.total_lines, covered),
        covered
    );

    drop(src);
    let _ = std::fs::remove_file(path);
}
