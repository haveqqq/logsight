//! Memory-mapped file source, encoding detection and the background line index.
//!
//! The index is *sparse*: one `u64` byte offset per block of
//! [`LINES_PER_BLOCK`] lines. Resolving a line therefore costs at most
//! `LINES_PER_BLOCK - 1` `memchr` calls from the block start, while memory
//! stays tiny (1 GB / ~100 B per line / 64 ≈ 160 K offsets ≈ 1.3 MB).
//!
//! One long-lived thread owns all index mutation. It can be pointed at a new
//! mmap (file grew / follow-tail) without restarting, and it rolls back the
//! previously "unterminated last line" before indexing the tail of the file,
//! so a growing file never yields duplicated line numbers.

use std::borrow::Cow;
use std::fs::File;
use std::io;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use memchr::{memchr, memmem};

use crate::levels::{self, Counts, Level, COUNT};

/// Line offsets are stored once per this many lines.
pub const LINES_PER_BLOCK: usize = 64;

/// ERROR/WARN/INFO counts of one index block.
///
/// One `u8` per level is enough — a block holds [`LINES_PER_BLOCK`] lines, so a
/// counter never saturates — and costs 3 bytes per block: a 6.5 M-line file
/// spends ~300 KB on the whole density map. The map therefore never re-reads
/// the file, it aggregates what the index pass already classified.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct BlockLevels {
    pub error: u8,
    pub warn: u8,
    pub info: u8,
}

impl BlockLevels {
    /// Levels the map draws; DEBUG/TRACE/Unknown/OTHER are not counted.
    fn slot(&mut self, l: Level) -> Option<&mut u8> {
        match l {
            Level::Error => Some(&mut self.error),
            Level::Warn => Some(&mut self.warn),
            Level::Info => Some(&mut self.info),
            _ => None,
        }
    }

    pub fn add(&mut self, l: Level) {
        if let Some(slot) = self.slot(l) {
            *slot = slot.saturating_add(1);
        }
    }

    pub fn sub(&mut self, l: Level) {
        if let Some(slot) = self.slot(l) {
            *slot = slot.saturating_sub(1);
        }
    }

    pub fn get(&self, l: Level) -> u8 {
        match l {
            Level::Error => self.error,
            Level::Warn => self.warn,
            Level::Info => self.info,
            _ => 0,
        }
    }
}
/// How often the index pass publishes progress / re-checks cancellation.
const PUBLISH_BYTES: usize = 1 << 20;

// ---------------------------------------------------------------- encoding

/// How many leading bytes are sampled for encoding detection.
pub const SAMPLE_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Encoding {
    Utf8,
    Utf16Le,
    Utf16Be,
    Gbk,
    Big5,
    ShiftJis,
    Windows1252,
    /// Anything else `chardetng` reports (EUC-KR, EUC-JP, ISO-8859-x, …). Kept
    /// as-is so those files still decode correctly instead of turning into
    /// windows-1252 mojibake. Equality is by pointer, which is stable because
    /// `encoding_rs` hands out one static per encoding.
    Other(&'static encoding_rs::Encoding),
}

impl Encoding {
    /// The encodings offered in the UI dropdown (plus "auto" = detection).
    pub const CHOICES: [Encoding; 7] = [
        Encoding::Utf8,
        Encoding::Utf16Le,
        Encoding::Utf16Be,
        Encoding::Gbk,
        Encoding::Big5,
        Encoding::ShiftJis,
        Encoding::Windows1252,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Encoding::Utf8 => "UTF-8",
            Encoding::Utf16Le => "UTF-16LE",
            Encoding::Utf16Be => "UTF-16BE",
            Encoding::Gbk => "GBK",
            Encoding::Big5 => "Big5",
            Encoding::ShiftJis => "Shift_JIS",
            Encoding::Windows1252 => "Windows-1252",
            Encoding::Other(e) => e.name(),
        }
    }

    pub const fn nl_width(self) -> usize {
        match self {
            Encoding::Utf16Le | Encoding::Utf16Be => 2,
            _ => 1,
        }
    }

    /// Decode one line's raw bytes. Allocation only happens when the bytes are
    /// not already valid UTF-8 (or for UTF-16/GBK), which is the whole point:
    /// we never build a `String` for the file, only for rendered lines.
    pub fn decode<'a>(self, bytes: &'a [u8]) -> Cow<'a, str> {
        let s = match self {
            Encoding::Utf8 => String::from_utf8_lossy(bytes),
            Encoding::Utf16Le => {
                let end = bytes.len() & !1;
                encoding_rs::UTF_16LE
                    .decode_without_bom_handling(&bytes[..end])
                    .0
            }
            Encoding::Utf16Be => {
                let end = bytes.len() & !1;
                encoding_rs::UTF_16BE
                    .decode_without_bom_handling(&bytes[..end])
                    .0
            }
            Encoding::Gbk => encoding_rs::GBK.decode_without_bom_handling(bytes).0,
            Encoding::Big5 => encoding_rs::BIG5.decode_without_bom_handling(bytes).0,
            Encoding::ShiftJis => encoding_rs::SHIFT_JIS.decode_without_bom_handling(bytes).0,
            Encoding::Windows1252 => {
                encoding_rs::WINDOWS_1252
                    .decode_without_bom_handling(bytes)
                    .0
            }
            Encoding::Other(e) => e.decode_without_bom_handling(bytes).0,
        };
        match s.strip_prefix('\u{feff}') {
            Some(rest) if rest.len() != s.len() => Cow::Owned(rest.to_string()),
            _ => s,
        }
    }

    /// Detect the encoding of a leading sample.
    ///
    /// Order: BOM, NUL-density UTF-16 (BOM-less files), strict UTF-8 on whole
    /// lines, `chardetng`, then UTF-8 with replacement characters. The UTF-16
    /// step has to come before the UTF-8 check because BOM-less UTF-16 ASCII is
    /// byte-valid UTF-8 full of NULs, i.e. the check would happily mis-claim it.
    pub fn detect(sample: &[u8]) -> Encoding {
        let sample = &sample[..sample.len().min(SAMPLE_BYTES)];
        if sample.is_empty() {
            return Encoding::Utf8;
        }
        if sample.starts_with(&[0xEF, 0xBB, 0xBF]) {
            return Encoding::Utf8;
        }
        if sample.starts_with(&[0xFF, 0xFE]) {
            return Encoding::Utf16Le;
        }
        if sample.starts_with(&[0xFE, 0xFF]) {
            return Encoding::Utf16Be;
        }
        if let Some(enc) = utf16_from_nul_density(sample) {
            return enc;
        }
        // Only whole lines: a sample that ends mid-character must not make a
        // UTF-8 file look invalid.
        let sample = whole_lines(sample);
        if utf8_like(sample) {
            return Encoding::Utf8;
        }
        if let Some(enc) = guess(sample) {
            return enc;
        }
        Encoding::Utf8
    }
}

/// Up to and including the last newline (the caller's sample is an arbitrary
/// byte cut, not a line boundary).
fn whole_lines(sample: &[u8]) -> &[u8] {
    match memchr::memrchr(b'\n', sample) {
        Some(i) => &sample[..=i],
        None => sample,
    }
}

/// Is this sample UTF-8, allowing for a little damage?
///
/// A log written by a UTF-8 program can contain a few corrupt bytes (a killed
/// writer, a binary blob injected mid-line). Re-labelling the whole file as a
/// legacy code page then turns every CJK/Cyrillic character into mojibake,
/// which is a much worse failure than a couple of U+FFFD. Legacy CJK text, on
/// the other hand, has almost no valid UTF-8 sequences: nearly every high byte
/// is part of an invalid one.
fn utf8_like(sample: &[u8]) -> bool {
    let bad = invalid_utf8_bytes(sample);
    if bad == 0 {
        return true;
    }
    if bad <= 2 {
        return true;
    }
    let high = sample.iter().filter(|b| **b >= 0x80).count();
    bad * 20 <= high
}

/// Total length of the invalid UTF-8 sequences in `bytes`. A truncated
/// sequence at the very end is ignored: it is a cut, not a verdict.
fn invalid_utf8_bytes(bytes: &[u8]) -> usize {
    let mut pos = 0usize;
    let mut bad = 0usize;
    while pos < bytes.len() {
        match std::str::from_utf8(&bytes[pos..]) {
            Ok(_) => break,
            Err(e) => {
                pos += e.valid_up_to();
                match e.error_len() {
                    Some(n) => {
                        bad += n;
                        pos += n;
                    }
                    None => break,
                }
            }
        }
    }
    bad
}

/// BOM-less UTF-16: ASCII-dominated UTF-16 leaves a NUL in every other byte.
fn utf16_from_nul_density(sample: &[u8]) -> Option<Encoding> {
    let pairs = sample.len() / 2;
    if pairs < 4 {
        return None;
    }
    let n = pairs.min(4096);
    let (mut le, mut be) = (0usize, 0usize);
    for c in sample.chunks_exact(2).take(n) {
        if c[1] == 0 && c[0] != 0 {
            le += 1;
        } else if c[0] == 0 && c[1] != 0 {
            be += 1;
        }
    }
    if le * 4 > n * 3 {
        Some(Encoding::Utf16Le)
    } else if be * 4 > n * 3 {
        Some(Encoding::Utf16Be)
    } else {
        None
    }
}

/// Statistical guess for single-byte / legacy CJK text.
fn guess(sample: &[u8]) -> Option<Encoding> {
    let mut detector = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Allow);
    detector.feed(sample, true);
    let enc = detector.guess(None, chardetng::Utf8Detection::Allow);
    Some(if enc == encoding_rs::UTF_8 {
        Encoding::Utf8
    } else if enc == encoding_rs::UTF_16LE {
        Encoding::Utf16Le
    } else if enc == encoding_rs::UTF_16BE {
        Encoding::Utf16Be
    } else if enc == encoding_rs::GBK || enc == encoding_rs::GB18030 {
        Encoding::Gbk
    } else if enc == encoding_rs::BIG5 {
        Encoding::Big5
    } else if enc == encoding_rs::SHIFT_JIS {
        Encoding::ShiftJis
    } else if enc == encoding_rs::WINDOWS_1252 {
        Encoding::Windows1252
    } else {
        Encoding::Other(enc)
    })
}

// -------------------------------------------------------------------- mmap

pub enum Mapped {
    Map(memmap2::Mmap),
    Empty,
}

impl Deref for Mapped {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match self {
            Mapped::Map(m) => &m[..],
            Mapped::Empty => &[],
        }
    }
}

fn map_file(file: &File, len: u64) -> io::Result<Mapped> {
    if len == 0 {
        return Ok(Mapped::Empty);
    }
    // Safety: read-only mapping of an immutable-by-convention log file. We never
    // write through it and keep the File alive for the mapping's lifetime.
    let mmap = unsafe { memmap2::MmapOptions::new().len(len as usize).map(file)? };
    Ok(Mapped::Map(mmap))
}

/// An open file plus its current mapping.
pub struct Source {
    pub path: PathBuf,
    pub file: File,
    pub data: Arc<Mapped>,
    pub len: u64,
    /// Encoding used to decode right now: `detected` unless the user overrode it.
    pub enc: Encoding,
    /// What detection concluded at open time, so switching back to "auto"
    /// does not have to re-read the file.
    pub detected: Encoding,
}

/// What a re-stat of the watched path found. The UI reacts differently to
/// growth (extend the index) and to a reset (rebuild it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refresh {
    /// Nothing changed.
    Unchanged,
    /// The same file grew; the mapping was replaced.
    Grew,
    /// The path now holds a shorter file: truncated in place, or rotated and
    /// recreated. The source was reopened, so old byte offsets are meaningless.
    Reset,
}

impl Source {
    pub fn open(path: impl AsRef<Path>) -> io::Result<Source> {
        let path = path.as_ref().to_path_buf();
        let file = File::open(&path)?;
        let len = file.metadata()?.len();
        let data = Arc::new(map_file(&file, len)?);
        let enc = Encoding::detect(&data[..data.len().min(SAMPLE_BYTES)]);
        Ok(Source {
            path,
            file,
            data,
            len,
            enc,
            detected: enc,
        })
    }

    /// Re-stat the file. Returns [`Refresh::Reset`] when the path now holds a
    /// shorter file, and reopens it in that case.
    ///
    /// The *path* is what a tail reader must follow, not the handle it opened:
    /// on rotation the handle keeps pointing at the renamed old file, which
    /// never grows again. A path that is briefly missing (rotated away, new
    /// file not created yet) is not an error; the next event re-checks it.
    pub fn refresh(&mut self) -> io::Result<Refresh> {
        let path_len = match std::fs::metadata(&self.path) {
            Ok(m) => m.len(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => self.len,
            Err(e) => return Err(e),
        };
        if path_len < self.len {
            self.reopen()?;
            return Ok(Refresh::Reset);
        }
        let len = self.file.metadata()?.len();
        if len == self.len {
            return Ok(Refresh::Unchanged);
        }
        self.data = Arc::new(map_file(&self.file, len)?);
        self.len = len;
        Ok(Refresh::Grew)
    }

    /// Open the path again: new handle, new mapping, new length. The encoding
    /// choice is kept — a rotating log stream does not change its encoding.
    fn reopen(&mut self) -> io::Result<()> {
        let file = File::open(&self.path)?;
        let len = file.metadata()?.len();
        self.data = Arc::new(map_file(&file, len)?);
        self.file = file;
        self.len = len;
        Ok(())
    }
}

// ------------------------------------------------------------------- index

#[inline]
pub fn find_nl(data: &[u8], enc: Encoding) -> Option<usize> {
    match enc {
        Encoding::Utf16Le => memmem::find(data, &[0x0A, 0x00]),
        Encoding::Utf16Be => memmem::find(data, &[0x00, 0x0A]),
        _ => memchr(0x0A, data),
    }
}

pub struct LineIndex {
    /// Byte offset of line `block * LINES_PER_BLOCK`. Always has at least one
    /// entry (0) so that block 0 resolves even for an empty file.
    pub starts: Vec<u64>,
    pub total_lines: usize,
    /// Bytes fully scanned; every line below `total_lines` is resolvable.
    pub scanned: u64,
    pub done: bool,
    pub elapsed_ms: u64,
    pub counts: Counts,
    /// Offset of a trailing line without a terminator; rolled back when the
    /// file grows so the line is not counted twice.
    pub partial_start: Option<u64>,
    /// Per-block density-map counters: `block_levels[b]` covers lines
    /// `b * LINES_PER_BLOCK .. (b + 1) * LINES_PER_BLOCK`. Only complete blocks
    /// live here, so an entry is never rewritten once pushed; the block that is
    /// still filling is [`Self::block_tail`].
    pub block_levels: Vec<BlockLevels>,
    /// Counters of the block after `block_levels`, i.e. the one being filled.
    /// Kept as a separate scalar so `block_levels` can grow by whole blocks.
    pub block_tail: BlockLevels,
    /// Longest line seen so far, in bytes, terminator excluded. Published with
    /// the index so the UI can size the horizontal scroll range without
    /// measuring every line again.
    ///
    /// It only ever grows: rolling back a trailing partial line leaves the
    /// value as an upper bound, and an overestimated scroll range is harmless
    /// (a few empty pixels on the right), whereas recomputing the maximum after
    /// every rollback would mean a second pass over the file.
    pub max_line_len: usize,
}

impl Default for LineIndex {
    fn default() -> Self {
        Self {
            starts: vec![0],
            total_lines: 0,
            scanned: 0,
            done: false,
            elapsed_ms: 0,
            counts: Counts::default(),
            block_levels: Vec::new(),
            block_tail: BlockLevels::default(),
            partial_start: None,
            max_line_len: 0,
        }
    }
}

impl LineIndex {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn progress(&self, len: u64) -> f32 {
        if len == 0 {
            return 1.0;
        }
        (self.scanned as f64 / len as f64).min(1.0) as f32
    }
}

pub struct Indexer {
    pub index: Arc<Mutex<LineIndex>>,
    data: Arc<Mutex<(Arc<Mapped>, u64)>>,
    target: Arc<AtomicU64>,
    gen: Arc<AtomicU64>,
    reset: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    enc: Encoding,
    handle: Option<JoinHandle<()>>,
}

impl Indexer {
    pub fn spawn(
        index: Arc<Mutex<LineIndex>>,
        data: Arc<Mapped>,
        len: u64,
        enc: Encoding,
    ) -> Indexer {
        let shared = Arc::new(Mutex::new((data, len)));
        let target = Arc::new(AtomicU64::new(len));
        let gen = Arc::new(AtomicU64::new(0));
        let reset = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let handle = {
            let index = index.clone();
            let shared = shared.clone();
            let target = target.clone();
            let gen = gen.clone();
            let reset = reset.clone();
            let stop = stop.clone();
            thread::Builder::new()
                .name("logsight-index".into())
                .spawn(move || index_loop(index, shared, target, gen, reset, stop, enc))
                .ok()
        };
        Indexer {
            index,
            data: shared,
            target,
            gen,
            reset,
            stop,
            enc,
            handle,
        }
    }

    /// Point the indexer at a fresh mapping of a (possibly larger) file.
    pub fn set_data(&self, data: Arc<Mapped>, len: u64) {
        *self.data.lock().unwrap() = (data, len);
        self.target.store(len, Ordering::Relaxed);
        self.gen.fetch_add(1, Ordering::SeqCst);
    }

    /// File was truncated or rotated: drop the index and start over.
    pub fn reset(&self, data: Arc<Mapped>, len: u64) {
        self.reset.store(true, Ordering::SeqCst);
        self.set_data(data, len);
    }

    pub fn encoding(&self) -> Encoding {
        self.enc
    }
}

impl Drop for Indexer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        self.gen.fetch_add(1, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn index_loop(
    index: Arc<Mutex<LineIndex>>,
    data: Arc<Mutex<(Arc<Mapped>, u64)>>,
    target: Arc<AtomicU64>,
    gen: Arc<AtomicU64>,
    reset: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    enc: Encoding,
) {
    let mut prev_data: Option<Arc<Mapped>> = None;
    let mut seen_gen = u64::MAX;
    while !stop.load(Ordering::SeqCst) {
        let my_gen = gen.load(Ordering::SeqCst);
        let (data_arc, len) = {
            let g = data.lock().unwrap();
            (g.0.clone(), g.1)
        };
        // The mapping was replaced: the previous trailing partial line is now
        // continued, so drop it before scanning the tail.
        if my_gen != seen_gen {
            if let Some(old) = prev_data.take() {
                let mut g = index.lock().unwrap();
                rollback_partial(&old, &mut g, enc);
            }
            if reset.swap(false, Ordering::SeqCst) {
                *index.lock().unwrap() = LineIndex::new();
            }
            seen_gen = my_gen;
        }
        prev_data = Some(data_arc.clone());

        let end = len
            .min(target.load(Ordering::Relaxed))
            .min(data_arc.len() as u64);
        let scanned = index.lock().unwrap().scanned;
        if scanned >= end {
            index.lock().unwrap().done = true;
            thread::sleep(Duration::from_millis(40));
            continue;
        }
        let t0 = Instant::now();
        let complete = index_range(&data_arc, scanned, end, enc, &index, &|| {
            gen.load(Ordering::SeqCst) != my_gen || stop.load(Ordering::SeqCst)
        });
        let ms = t0.elapsed().as_millis() as u64;
        let mut g = index.lock().unwrap();
        g.elapsed_ms += ms;
        g.done = complete && g.scanned >= end;
    }
}

/// Remove the trailing line that had no terminator from the index.
pub fn rollback_partial(data: &[u8], idx: &mut LineIndex, _enc: Encoding) {
    let Some(start) = idx.partial_start.take() else {
        return;
    };
    let start = start as usize;
    if idx.total_lines == 0 {
        return;
    }
    let last = idx.total_lines - 1;
    // The line was the first of its block: the block start (and with it the
    // whole block entry) goes away.
    let boundary = last % LINES_PER_BLOCK == 0 && idx.starts.len() > 1;
    if boundary {
        idx.starts.pop();
    }
    let end = data.len().min(start + levels::SCAN_LIMIT);
    if start < data.len() {
        let lvl = levels::classify(&data[start..end]);
        idx.counts.sub(lvl);
        // Same rollback for the density map. The line counted into the block
        // that is still filling — unless it was the line that completed a
        // block, which is already published: then the block is dropped and the
        // re-scan rebuilds it, so `starts` and `block_levels` stay aligned.
        if idx.total_lines % LINES_PER_BLOCK == 0 {
            idx.block_levels.pop();
            idx.block_tail = BlockLevels::default();
        } else if boundary {
            idx.block_tail = BlockLevels::default();
        } else {
            idx.block_tail.sub(lvl);
        }
    }
    idx.total_lines = last;
    idx.scanned = start as u64;
}

/// Index `data[start..end)`, appending to `idx`. Publishes progress every
/// [`PUBLISH_BYTES`] and checks `stop` at the same points.
pub fn index_range(
    data: &[u8],
    start: u64,
    end: u64,
    enc: Encoding,
    idx: &Mutex<LineIndex>,
    stop: &dyn Fn() -> bool,
) -> bool {
    let nl_w = enc.nl_width();
    let end = (end as usize).min(data.len());
    let mut pos = start as usize;
    let (mut total, mut partial, mut max_len, mut tail, mut known) = {
        let g = idx.lock().unwrap();
        (
            g.total_lines,
            g.partial_start,
            g.max_line_len,
            g.block_tail,
            // Blocks whose counters are already published — the structural
            // guard that decides whether the block that just ended still needs
            // its entry pushed, with no flag that could drift out of sync.
            g.block_levels.len(),
        )
    };
    // Block start offsets discovered since the last publish. `total` is the
    // absolute line counter (already published + pending), which keeps the
    // 64-line block alignment correct across publishes.
    let mut pending_starts: Vec<u64> = Vec::new();
    // Blocks completed since the last publish, in order.
    let mut pending_blocks: Vec<BlockLevels> = Vec::new();
    let mut pending_counts = Counts::default();
    let mut reported = pos;
    let mut stopped = false;

    // Publish progress and upper-bound the amount of state the scanner holds.
    macro_rules! publish {
        () => {{
            let mut g = idx.lock().unwrap();
            if !pending_starts.is_empty() {
                g.starts.extend_from_slice(&pending_starts);
                pending_starts.clear();
            }
            let done = total / LINES_PER_BLOCK;
            g.block_levels.truncate(done);
            g.block_levels.extend_from_slice(&pending_blocks);
            pending_blocks.clear();
            g.block_tail = tail;
            g.total_lines = total;
            for k in 0..COUNT {
                g.counts.0[k] += pending_counts.0[k];
                pending_counts.0[k] = 0;
            }
            g.scanned = pos as u64;
            g.partial_start = partial;
            g.max_line_len = max_len;
        }};
    }

    while pos < end {
        if pos - reported >= PUBLISH_BYTES {
            publish!();
            reported = pos;
            if stop() {
                stopped = true;
                break;
            }
        }
        let line_start = pos;
        let (line_end, next) = match find_nl(&data[pos..end], enc) {
            Some(n) => (pos + n, pos + n + nl_w),
            None => (end, end),
        };
        // starts[0] is pre-seeded with 0 by LineIndex::new()
        if total % LINES_PER_BLOCK == 0 && total > 0 {
            pending_starts.push(line_start as u64);
            // This line opens a new block, so the previous one is complete.
            // Push it only if it is not already accounted for (it is, when the
            // previous pass ended exactly on that boundary).
            if known < total / LINES_PER_BLOCK {
                pending_blocks.push(tail);
                tail = BlockLevels::default();
                known += 1;
            }
        }
        let probe_end = line_end.min(line_start + levels::SCAN_LIMIT);
        let level = levels::classify(&data[line_start..probe_end]);
        pending_counts.add(level);
        tail.add(level);
        max_len = max_len.max(line_end - line_start);
        total += 1;
        // `line_end == end` can only happen when no terminator was found, i.e.
        // this is a trailing line that the file may still be writing to.
        partial = if line_end == end {
            Some(line_start as u64)
        } else {
            None
        };
        pos = next;
    }

    // The scan stopped exactly on a block boundary, so no following line opened
    // the next block and the one `tail` holds is complete: push it first, and
    // `block_levels.len() == total / LINES_PER_BLOCK` holds again on return.
    if total > 0 && total % LINES_PER_BLOCK == 0 && known < total / LINES_PER_BLOCK {
        pending_blocks.push(tail);
        tail = BlockLevels::default();
    }
    publish!();
    !stopped
}

/// Byte range of `line` without its terminator (and without a trailing `\r`).
pub fn line_range(
    data: &[u8],
    idx: &LineIndex,
    enc: Encoding,
    line: usize,
) -> Option<(usize, usize)> {
    if line >= idx.total_lines {
        return None;
    }
    let nl_w = enc.nl_width();
    let block = line / LINES_PER_BLOCK;
    let rem = line % LINES_PER_BLOCK;
    let mut pos = *idx.starts.get(block)? as usize;
    for _ in 0..rem {
        let n = find_nl(data.get(pos..)?, enc)?;
        pos += n + nl_w;
        if pos > data.len() {
            return None;
        }
    }
    let mut end = match find_nl(data.get(pos..)?, enc) {
        Some(n) => pos + n,
        None => data.len(),
    };
    // trim CR (CRLF); for UTF-16 that is a two-byte unit
    if nl_w == 1 {
        if end > pos && data[end - 1] == b'\r' {
            end -= 1;
        }
    } else if end >= pos + 2 {
        match enc {
            Encoding::Utf16Le => {
                if data[end - 1] == 0 && data[end - 2] == 0x0D {
                    end -= 2;
                }
            }
            Encoding::Utf16Be => {
                if data[end - 2] == 0 && data[end - 1] == 0x0D {
                    end -= 2;
                }
            }
            _ => {}
        }
    }
    Some((pos, end))
}

/// Convenience: decoded text of one line.
pub fn line_text(data: &[u8], idx: &LineIndex, enc: Encoding, line: usize) -> Option<String> {
    let (a, b) = line_range(data, idx, enc, line)?;
    Some(enc.decode(&data[a..b]).into_owned())
}

/// Classify a line by number (used by filter predicates / level counts in UI).
pub fn line_level(data: &[u8], idx: &LineIndex, enc: Encoding, line: usize) -> Level {
    match line_range(data, idx, enc, line) {
        Some((a, b)) => levels::classify(&data[a..b.min(a + levels::SCAN_LIMIT)]),
        None => Level::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(bytes: &[u8]) -> (Arc<Mapped>, LineIndex) {
        // write to a temp file so we exercise the real mmap path
        let dir = std::env::temp_dir().join("logsight-tests");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!(
            "idx-{}-{:?}.log",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::write(&path, bytes).unwrap();
        let src = Source::open(&path).unwrap();
        let m = Mutex::new(LineIndex::new());
        index_range(&src.data, 0, src.len, src.enc, &m, &|| false);
        let out = m.into_inner().unwrap();
        let _ = std::fs::remove_file(&path);
        (src.data.clone(), out)
    }

    fn lines_of(bytes: &[u8]) -> Vec<String> {
        let (data, idx) = build(bytes);
        (0..idx.total_lines)
            .map(|i| line_text(&data, &idx, Encoding::Utf8, i).unwrap())
            .collect()
    }

    #[test]
    fn simple_lines() {
        assert_eq!(lines_of(b"a\nb\nc\n"), vec!["a", "b", "c"]);
        assert_eq!(lines_of(b"a\nb\nc"), vec!["a", "b", "c"]);
    }

    #[test]
    fn crlf_is_trimmed() {
        assert_eq!(lines_of(b"a\r\nb\r\n"), vec!["a", "b"]);
    }

    #[test]
    fn empty_file_has_no_lines() {
        let (_, idx) = build(b"");
        assert_eq!(idx.total_lines, 0);
        assert!(idx.done || idx.scanned == 0);
    }

    #[test]
    fn blank_lines_are_lines() {
        assert_eq!(lines_of(b"a\n\nb\n"), vec!["a", "", "b"]);
    }

    #[test]
    fn block_boundaries_resolve() {
        let mut s = String::new();
        for i in 0..1000 {
            s.push_str(&format!("line-{i}\n"));
        }
        let got = lines_of(s.as_bytes());
        assert_eq!(got.len(), 1000);
        for (i, l) in got.iter().enumerate() {
            assert_eq!(l, &format!("line-{i}"), "mismatch at {i}");
        }
    }

    #[test]
    fn huge_single_line() {
        let mut v = vec![b'x'; 1 << 20];
        v.push(b'\n');
        v.extend_from_slice(b"tail\n");
        let got = lines_of(&v);
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].len(), 1 << 20);
        assert_eq!(got[1], "tail");
    }

    #[test]
    fn counts_only_prefix() {
        let (_, idx) = build(b"INFO ok\nERROR no\nnope\nWARN hmm\n");
        assert_eq!(idx.total_lines, 4);
        assert_eq!(idx.counts.get(Level::Info), 1);
        assert_eq!(idx.counts.get(Level::Error), 1);
        assert_eq!(idx.counts.get(Level::Warn), 1);
        assert_eq!(idx.counts.get(Level::Unknown), 1);
    }

    #[test]
    fn partial_tail_is_rolled_back_then_reindexed() {
        let dir = std::env::temp_dir().join("logsight-tests");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("grow-{}.log", std::process::id()));
        std::fs::write(&path, b"one\ntw").unwrap();
        let mut src = Source::open(&path).unwrap();
        let m = Mutex::new(LineIndex::new());
        index_range(&src.data, 0, src.len, src.enc, &m, &|| false);
        {
            let mut g = m.lock().unwrap();
            assert_eq!(g.total_lines, 2);
            assert_eq!(g.partial_start, Some(4));
            rollback_partial(&src.data, &mut g, src.enc);
            assert_eq!(g.total_lines, 1);
            assert_eq!(g.scanned, 4);
        }
        // file grows: finish the second line and append a third. Use an
        // append handle: Windows refuses to truncate a file that this process
        // still has mapped.
        {
            use std::io::Write;
            let mut f = std::fs::OpenOptions::new()
                .append(true)
                .open(&path)
                .unwrap();
            f.write_all(b"o\nthree\n").unwrap();
        }
        assert_eq!(src.refresh().unwrap(), Refresh::Grew);
        index_range(&src.data, 4, src.len, src.enc, &m, &|| false);
        let g = m.lock().unwrap();
        assert_eq!(g.total_lines, 3);
        assert_eq!(line_text(&src.data, &g, src.enc, 1).unwrap(), "two");
        assert_eq!(line_text(&src.data, &g, src.enc, 2).unwrap(), "three");
        drop(g);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn rotation_reopens_the_new_shorter_file() {
        let dir = std::env::temp_dir().join("logsight-tests");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("rotate-{}.log", std::process::id()));
        let old = dir.join(format!("rotate-{}.log.1", std::process::id()));
        std::fs::write(&path, b"old one\nold two\nold three\n").unwrap();
        let mut src = Source::open(&path).unwrap();
        let old_len = src.len;
        assert_eq!(src.refresh().unwrap(), Refresh::Unchanged);

        // Rotation as a log writer does it: rename away, create a new file.
        let _ = std::fs::remove_file(&old);
        std::fs::rename(&path, &old).unwrap();
        std::fs::write(&path, b"new one\n").unwrap();

        assert_eq!(src.refresh().unwrap(), Refresh::Reset);
        assert!(src.len < old_len, "{} !< {old_len}", src.len);
        assert_eq!(&src.data[..], b"new one\n");
        assert_eq!(src.len, 8);

        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&old);
    }
}
