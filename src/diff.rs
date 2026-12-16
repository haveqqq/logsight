//! Line-level diff of two log files.
//!
//! Lines are compared by a 64-bit hash of their decoded text, never by their
//! bytes: both files are scanned once into `(line offsets, line hashes)`, the
//! common prefix and suffix are trimmed, and Myers' O(ND) algorithm runs on the
//! differing middle only. That is what makes "100 000 lines with three edits"
//! a few milliseconds of work and a handful of kilobytes of memory.
//!
//! Limits (deliberate, and reported as [`Diff::degraded`] rather than hidden):
//! Myers' trace is O(D²) memory and its worst case is O(N·D) time, so the
//! search stops at [`MAX_D`] edits or [`MAX_STEPS`] comparison steps. When it
//! does, the untrimmed middle is reported as one `Replace` block — prefix and
//! suffix are still exact, and the result is still a complete, ordered script.
//!
//! Everything here is pure (no egui, no I/O) so the viewer's decisions are unit
//! testable; `main.rs` owns the threads and the drawing.

use crate::file::{find_nl, Encoding};

/// Largest edit distance Myers will explore before degrading. Caps the trace at
/// `(MAX_D + 1)² × 4` bytes ≈ 16 MB and the search at ~4 M diagonal steps.
pub const MAX_D: usize = 2000;
/// Largest number of line comparisons (snake extensions + diagonal steps)
/// before degrading; the O(N·D) guard for files with very long runs of equal
/// lines in a shuffled order.
pub const MAX_STEPS: u64 = 200_000_000;
/// Above this many lines on both sides together the indices are not worth
/// building (and do not fit the `i32` arithmetic of the search): degrade.
const MAX_LINES: usize = 1_000_000_000;

/// One hunk of the line-level diff. `a` / `b` are 0-based line numbers in the
/// left / right file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hunk {
    /// `len` identical lines starting at `a` in the left and `b` in the right.
    Equal { a: usize, b: usize, len: usize },
    /// `len` lines present only in the left file.
    Delete { a: usize, len: usize },
    /// `len` lines present only in the right file.
    Insert { b: usize, len: usize },
    /// `del` left lines replaced by `ins` right lines (both non-zero).
    Replace {
        a: usize,
        b: usize,
        del: usize,
        ins: usize,
    },
}

impl Hunk {
    /// True for Delete / Insert / Replace — the hunks F7 jumps between.
    pub fn is_change(&self) -> bool {
        !matches!(self, Hunk::Equal { .. })
    }

    /// Lines this hunk takes from the left file.
    pub fn a_len(&self) -> usize {
        match *self {
            Hunk::Equal { len, .. } | Hunk::Delete { len, .. } => len,
            Hunk::Insert { .. } => 0,
            Hunk::Replace { del, .. } => del,
        }
    }

    /// Lines this hunk takes from the right file.
    pub fn b_len(&self) -> usize {
        match *self {
            Hunk::Equal { len, .. } | Hunk::Insert { len, .. } => len,
            Hunk::Delete { .. } => 0,
            Hunk::Replace { ins, .. } => ins,
        }
    }
}

/// `+added / -removed / =equal` for the diff summary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Stats {
    /// Lines only in the right file (inserts plus the new side of a replace).
    pub added: usize,
    /// Lines only in the left file (deletes plus the old side of a replace).
    pub removed: usize,
    /// Lines present unchanged in both files.
    pub equal: usize,
}

/// The result of comparing two hash sequences.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diff {
    pub hunks: Vec<Hunk>,
    pub stats: Stats,
    /// The differing middle exceeded [`MAX_D`] / [`MAX_STEPS`] and was reported
    /// as one `Replace` block instead of a line-by-line script.
    pub degraded: bool,
}

/// 64-bit hash of one line's bytes.
///
/// FNV-style multiply/xor over 8-byte little-endian chunks, with the length
/// mixed into the seed so `"a"` and `"a\0"` cannot collide by construction.
/// Hash equality is taken as line equality: at 64 bits a false match on a log
/// file is a birthday collision away at ~4 000 000 000 distinct lines.
pub fn hash_line(bytes: &[u8]) -> u64 {
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ (bytes.len() as u64).wrapping_mul(PRIME);
    let mut chunks = bytes.chunks_exact(8);
    for c in &mut chunks {
        let w = u64::from_le_bytes(c.try_into().expect("8-byte chunk"));
        h ^= w;
        h = h.wrapping_mul(PRIME);
        h ^= h >> 31;
    }
    let mut tail = 0u64;
    for (i, b) in chunks.remainder().iter().enumerate() {
        tail |= (*b as u64) << (i * 8);
    }
    h ^= tail;
    h = h.wrapping_mul(PRIME);
    h ^ (h >> 29)
}

/// Trailing CR of a CRLF line, for the encoding's newline width.
fn trim_cr(line: &[u8], enc: Encoding) -> &[u8] {
    match enc {
        Encoding::Utf16Le => line.strip_suffix(&[0x0D, 0x00]).unwrap_or(line),
        Encoding::Utf16Be => line.strip_suffix(&[0x00, 0x0D]).unwrap_or(line),
        _ => line.strip_suffix(b"\r").unwrap_or(line),
    }
}

/// Scan `data` into one start offset and one hash per line.
///
/// Line splitting follows the viewer's own rules: `find_nl` for the encoding's
/// newline width, CR of a CRLF pair trimmed, a final line without a terminator
/// counted, and no phantom line after a trailing newline. The hash is taken
/// over the *decoded* line text, so the same text in two encodings compares
/// equal and invalid bytes hash as the `U+FFFD` the viewer would display.
pub fn scan_lines(data: &[u8], enc: Encoding) -> (Vec<u64>, Vec<u64>) {
    let nl_w = enc.nl_width();
    let mut starts = Vec::new();
    let mut hashes = Vec::new();
    let mut pos = 0usize;
    while pos < data.len() {
        starts.push(pos as u64);
        let rest = &data[pos..];
        let (content_end, next) = match find_nl(rest, enc) {
            Some(n) => (pos + n, pos + n + nl_w),
            None => (data.len(), data.len()),
        };
        let line = trim_cr(&data[pos..content_end], enc);
        hashes.push(hash_line(enc.decode(line).as_bytes()));
        pos = next;
    }
    (starts, hashes)
}

/// Raw bytes of line `line` (terminator and trailing CR excluded).
///
/// The end is found with `find_nl` from the line's start, exactly like the
/// single-file view does, so the diff view needs only `starts` — no per-line
/// length table.
pub fn line_bytes<'a>(
    data: &'a [u8],
    starts: &[u64],
    enc: Encoding,
    line: usize,
) -> Option<&'a [u8]> {
    let start = *starts.get(line)? as usize;
    if start > data.len() {
        return None;
    }
    let rest = &data[start..];
    let end = match find_nl(rest, enc) {
        Some(n) => start + n,
        None => data.len(),
    };
    Some(trim_cr(&data[start..end], enc))
}

/// One step of the edit script; `Equal(n)` is a run of `n` matching lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Equal(usize),
    Delete,
    Insert,
}

/// Myers' O(ND) shortest edit script over two hash slices.
///
/// Returns `None` when the edit distance exceeds `max_d`, the step budget runs
/// out, or the inputs are too large for the internal `i32` arithmetic; the
/// caller then degrades to a single change block.
fn myers(a: &[u64], b: &[u64], max_d: usize, max_steps: u64) -> Option<Vec<Step>> {
    let total = a.len().checked_add(b.len())?;
    if total > MAX_LINES {
        return None;
    }
    let n = a.len() as i32;
    let m = b.len() as i32;
    let cap = max_d.min(total) as i32;
    if cap <= 0 {
        return None;
    }
    // `v[k + zero]` is the furthest x reached on diagonal k for the previous d.
    let zero = cap + 1;
    let mut v = vec![0i32; (2 * cap + 3) as usize];
    // trace[d] holds the window k ∈ [-d, d] of v as it was before iteration d
    // (i.e. the state after d-1 edits). Windows instead of full copies keep the
    // trace at (D+1)² words instead of 2·D².
    let mut trace: Vec<Vec<i32>> = Vec::with_capacity(cap as usize + 1);
    let mut steps: u64 = 0;
    let mut found: Option<i32> = None;

    'outer: for d in 0..=cap {
        trace.push(v[(zero - d) as usize..=(zero + d) as usize].to_vec());
        let mut k = -d;
        while k <= d {
            let mut x =
                if k == -d || (k != d && v[(zero + k - 1) as usize] < v[(zero + k + 1) as usize]) {
                    v[(zero + k + 1) as usize]
                } else {
                    v[(zero + k - 1) as usize] + 1
                };
            let mut y = x - k;
            while x < n && y < m && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
                steps += 1;
                if steps > max_steps {
                    return None;
                }
            }
            steps += 1;
            if steps > max_steps {
                return None;
            }
            v[(zero + k) as usize] = x;
            if x >= n && y >= m {
                found = Some(d);
                break 'outer;
            }
            k += 2;
        }
    }

    let d_found = found?;
    // Walk the trace backwards from (n, m) to (0, 0), collecting the script in
    // reverse: every step is a snake of Equal lines followed (in reverse) by
    // the single Delete/Insert that entered that diagonal.
    let mut rev: Vec<Step> = Vec::new();
    let mut x = n;
    let mut y = m;
    for d in (1..=d_found).rev() {
        let prev = &trace[d as usize];
        let off = d;
        let at = |kk: i32| prev[(kk + off) as usize];
        let k = x - y;
        let prev_k = if k == -d || (k != d && at(k - 1) < at(k + 1)) {
            k + 1
        } else {
            k - 1
        };
        let prev_x = at(prev_k);
        let prev_y = prev_x - prev_k;
        if prev_k == k + 1 {
            // moved down: one line of b inserted at prev_y, then the snake
            let snake = x - prev_x;
            if snake > 0 {
                rev.push(Step::Equal(snake as usize));
            }
            rev.push(Step::Insert);
        } else {
            // moved right: one line of a deleted at prev_x, then the snake
            let snake = x - prev_x - 1;
            if snake > 0 {
                rev.push(Step::Equal(snake as usize));
            }
            rev.push(Step::Delete);
        }
        x = prev_x;
        y = prev_y;
    }
    // whatever is left is the snake along the main diagonal (d = 0)
    if x > 0 {
        rev.push(Step::Equal(x as usize));
    }
    rev.reverse();
    Some(rev)
}

/// Append one change block, typed by which sides have lines.
fn push_change(out: &mut Vec<Hunk>, a: usize, b: usize, del: usize, ins: usize) {
    match (del, ins) {
        (0, 0) => {}
        (d, 0) => out.push(Hunk::Delete { a, len: d }),
        (0, i) => out.push(Hunk::Insert { b, len: i }),
        (d, i) => out.push(Hunk::Replace {
            a,
            b,
            del: d,
            ins: i,
        }),
    }
}

/// Turn an edit script (relative to `a0` / `b0`) into hunks: a maximal run of
/// Deletes and Inserts between two Equal runs becomes one Replace (whichever
/// order Myers produced them in), a run with only one side becomes Delete or
/// Insert.
fn push_script(out: &mut Vec<Hunk>, script: &[Step], a0: usize, b0: usize) {
    let (mut a, mut b) = (a0, b0);
    let (mut del, mut ins) = (0usize, 0usize);
    let (mut da, mut db) = (a, b);
    for step in script {
        match *step {
            Step::Equal(n) => {
                if n == 0 {
                    continue;
                }
                push_change(out, da, db, del, ins);
                del = 0;
                ins = 0;
                out.push(Hunk::Equal { a, b, len: n });
                a += n;
                b += n;
                da = a;
                db = b;
            }
            Step::Delete => {
                del += 1;
                a += 1;
            }
            Step::Insert => {
                ins += 1;
                b += 1;
            }
        }
    }
    push_change(out, da, db, del, ins);
}

fn stats_of(hunks: &[Hunk]) -> Stats {
    let mut s = Stats::default();
    for h in hunks {
        match *h {
            Hunk::Equal { len, .. } => s.equal += len,
            Hunk::Delete { len, .. } => s.removed += len,
            Hunk::Insert { len, .. } => s.added += len,
            Hunk::Replace { del, ins, .. } => {
                s.removed += del;
                s.added += ins;
            }
        }
    }
    s
}

/// Diff two hash sequences with the default limits ([`MAX_D`], [`MAX_STEPS`]).
pub fn diff_hashes(a: &[u64], b: &[u64]) -> Diff {
    diff_hashes_limited(a, b, MAX_D)
}

/// Diff two hash sequences, stopping the Myers search after `max_d` edits.
pub fn diff_hashes_limited(a: &[u64], b: &[u64], max_d: usize) -> Diff {
    // 1. Trim the common prefix and suffix; these are the overwhelming majority
    //    of lines in real logs and need no search at all.
    let mut pre = 0;
    while pre < a.len() && pre < b.len() && a[pre] == b[pre] {
        pre += 1;
    }
    let mut suf = 0;
    while suf < a.len() - pre && suf < b.len() - pre && a[a.len() - 1 - suf] == b[b.len() - 1 - suf]
    {
        suf += 1;
    }
    let am = &a[pre..a.len() - suf];
    let bm = &b[pre..b.len() - suf];

    let mut hunks = Vec::new();
    let mut degraded = false;
    if pre > 0 {
        hunks.push(Hunk::Equal {
            a: 0,
            b: 0,
            len: pre,
        });
    }
    if !am.is_empty() || !bm.is_empty() {
        if am.is_empty() || bm.is_empty() {
            // pure append / truncate: no search needed, never degraded
            push_change(&mut hunks, pre, pre, am.len(), bm.len());
        } else {
            match myers(am, bm, max_d, MAX_STEPS) {
                Some(script) => push_script(&mut hunks, &script, pre, pre),
                None => {
                    degraded = true;
                    push_change(&mut hunks, pre, pre, am.len(), bm.len());
                }
            }
        }
    }
    if suf > 0 {
        hunks.push(Hunk::Equal {
            a: a.len() - suf,
            b: b.len() - suf,
            len: suf,
        });
    }
    let stats = stats_of(&hunks);
    Diff {
        hunks,
        stats,
        degraded,
    }
}

// ------------------------------------------------------------------ files

/// Everything the diff view needs from the two files: their line offsets (for
/// on-demand decoding) plus the diff itself. The per-line hashes are dropped
/// once the diff exists.
pub struct DiffDoc {
    pub a_starts: Vec<u64>,
    pub b_starts: Vec<u64>,
    pub a_enc: Encoding,
    pub b_enc: Encoding,
    pub diff: Diff,
}

impl DiffDoc {
    /// Raw bytes of line `line` of the left file.
    pub fn a_bytes<'a>(&self, a_data: &'a [u8], line: usize) -> Option<&'a [u8]> {
        line_bytes(a_data, &self.a_starts, self.a_enc, line)
    }

    /// Raw bytes of line `line` of the right file.
    pub fn b_bytes<'a>(&self, b_data: &'a [u8], line: usize) -> Option<&'a [u8]> {
        line_bytes(b_data, &self.b_starts, self.b_enc, line)
    }
}

/// Compare two whole files: hash every line of both, then diff the hashes.
pub fn diff_files(a: &[u8], a_enc: Encoding, b: &[u8], b_enc: Encoding) -> DiffDoc {
    let (a_starts, a_hashes) = scan_lines(a, a_enc);
    let (b_starts, b_hashes) = scan_lines(b, b_enc);
    let diff = diff_hashes(&a_hashes, &b_hashes);
    DiffDoc {
        a_starts,
        b_starts,
        a_enc,
        b_enc,
        diff,
    }
}

// ------------------------------------------------------------------- rows

/// One run of visual rows produced by one hunk in the side-by-side view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RowSeg {
    /// First visual row of the segment.
    pub row_start: usize,
    /// Index into the hunk list.
    pub hunk: usize,
    /// Number of visual rows (≥ 1).
    pub rows: usize,
}

/// What a visual row shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    Equal,
    Delete,
    Insert,
    Replace,
}

/// One visual row of the side-by-side view: which line of each file it shows.
/// `a` is `None` for an inserted line, `b` is `None` for a deleted line, and
/// both are `Some` for `Equal` and for the paired part of a `Replace`.
///
/// `kind` describes the *row*, not the hunk: inside a 1-into-3 `Replace`, row 0
/// is `Replace` (both sides), rows 1 and 2 are `Insert` (right side only).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    pub kind: RowKind,
    pub a: Option<usize>,
    pub b: Option<usize>,
}

/// Lay hunks out as side-by-side rows: Equal/Delete/Insert take `len` rows, a
/// Replace takes `max(del, ins)` rows pairing line `a + i` with `b + i` and
/// leaving the shorter side blank.
pub fn side_by_side_rows(hunks: &[Hunk]) -> (Vec<RowSeg>, usize) {
    let mut segs = Vec::with_capacity(hunks.len());
    let mut row = 0usize;
    for (i, h) in hunks.iter().enumerate() {
        let rows = match *h {
            Hunk::Replace { del, ins, .. } => del.max(ins),
            _ => h.a_len().max(h.b_len()),
        };
        if rows == 0 {
            continue;
        }
        segs.push(RowSeg {
            row_start: row,
            hunk: i,
            rows,
        });
        row += rows;
    }
    (segs, row)
}

/// Start row of every difference (non-Equal hunk) — what F7 / Shift+F7 step
/// through, and what "diff k / K" counts.
pub fn change_rows(hunks: &[Hunk], segs: &[RowSeg]) -> Vec<usize> {
    segs.iter()
        .filter(|s| hunks.get(s.hunk).is_some_and(Hunk::is_change))
        .map(|s| s.row_start)
        .collect()
}

/// The difference the view is looking at: index (0-based) into [`change_rows`]
/// of the last difference that starts at or above `top_row`, or `None` when no
/// difference starts there yet (so the first F7 press jumps to difference 0).
pub fn current_change(change_rows: &[usize], top_row: usize) -> Option<usize> {
    if change_rows.is_empty() {
        return None;
    }
    match change_rows.partition_point(|&r| r <= top_row) {
        0 => None,
        n => Some(n - 1),
    }
}

/// The lines shown on visual row `row`, or `None` past the last row.
pub fn row_at(hunks: &[Hunk], segs: &[RowSeg], row: usize) -> Option<Row> {
    let i = segs.partition_point(|s| s.row_start <= row);
    let seg = segs.get(i.checked_sub(1)?)?;
    let off = row.checked_sub(seg.row_start)?;
    if off >= seg.rows {
        return None;
    }
    Some(match *hunks.get(seg.hunk)? {
        Hunk::Equal { a, b, .. } => Row {
            kind: RowKind::Equal,
            a: Some(a + off),
            b: Some(b + off),
        },
        Hunk::Delete { a, .. } => Row {
            kind: RowKind::Delete,
            a: Some(a + off),
            b: None,
        },
        Hunk::Insert { b, .. } => Row {
            kind: RowKind::Insert,
            a: None,
            b: Some(b + off),
        },
        Hunk::Replace { a, b, del, ins } => {
            // The pairing is offset for offset; rows past the shorter side are
            // plain inserts (right only) or deletes (left only).
            let (la, lb) = (off < del, off < ins);
            Row {
                kind: if la && lb {
                    RowKind::Replace
                } else if la {
                    RowKind::Delete
                } else {
                    RowKind::Insert
                },
                a: la.then_some(a + off),
                b: lb.then_some(b + off),
            }
        }
    })
}
