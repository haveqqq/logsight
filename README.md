# LogSight

A fast, read-only viewer for very large log files (1 GB+), built with Rust + egui.
It borrows only the "big file + log colouring" half of something like EmEditor — it is a
viewer, not an editor.

- **mmap open** — the file is never read into memory; first frame is up in ~0.3–0.5 s
- **sparse line index** built in the background while you can already scroll
- only visible rows are decoded, highlighted and laid out (galley cache, no re-shaping)
- level filters with counts, literal/regex search, "only matching lines", follow-tail
- syslog / logback / Python / JSONL highlighting, `logsight.toml` for extra rules
- single executable, no runtime dependencies

## Build

```sh
cargo build --release
./target/release/logsight.exe            # Windows
./target/release/logsight                # macOS / Linux
```

Artifact: `target/release/logsight.exe` (~7.4 MB). Requires Rust 1.95+ (edition 2021).
Windows is the primary target; the code has no Windows-only logic except the RSS probe,
which has a Linux fallback and degrades to "n/a" elsewhere.

## Run

```sh
logsight big.log                       # open the viewer
logsight --toml rules.toml big.log     # extra highlight rules
logsight --follow app.log              # start in follow-tail mode
logsight --bench big.log               # headless benchmark (index/search/memory)
logsight --bench-window big.log        # measure real cold start, print, exit
logsight --bench-scroll big.log        # scroll 10 000 rows, print frame timings, exit
```

You can also drop a file onto the window, or use **Open**.

`logsight.toml` is picked up automatically from next to the exe, then from the current
directory (override with `--toml`); see `logsight.toml.example`.

## UI

| Area | Contents |
|------|----------|
| top bar | Open · file name + size · search box · `Aa` (case) · `.*` (regex) · only matches · follow · reload rules |
| filter bar | `all` + `ERROR / WARN / INFO / DEBUG / TRACE / OTHER` chips with line counts |
| main area | line numbers + virtual scroll; level colours; timestamps grey; JSON keys/strings/numbers coloured; ERROR rows have a dark red background and a red bar on the left |
| status bar | current line / visible rows · encoding · index progress or index time · match count + scan time · working set / private memory |

Shortcuts: `Ctrl+O` open · `Ctrl+F` focus search · `Ctrl+R` reload rules · `Esc` clear search.
Scrolling, `PageUp/PageDown`, `Home/End` work as usual.

Typing in the search box triggers a debounce-free scan of the whole file; while it runs the
status bar shows progress and the result replaces the previous one (the previous scan is
cancelled). With **only matches** off, matching lines stay where they are and the hits are
highlighted in place.

## Configuration

```toml
# logsight.toml — user rules are applied before the built-in ones, so they win
[[rules]]
name = "level"
pattern = '\b(ERROR|FATAL)\b'
color = "#ff6b81"
bold = true

[[rules]]
name = "tenant"
pattern = '\btenant=[a-z0-9-]+'
color = "#7fd1ff"
italic = true
enabled = false          # optional, default true
```

Supported keys: `name`, `pattern` (regex), `color` (`#rrggbb` / `#rgb` / `#rrggbbaa`),
`bold`, `italic`, `background`, `enabled`.
A broken TOML file, a bad colour or an invalid regex shows a red message in the filter bar —
built-in rules keep working, nothing panics. Built-in rules cover ISO/syslog/bracketed
timestamps, level keywords, JSON keys/strings/numbers, UUIDs, IPs, Java thread+logger names,
Python frames and quoted strings.

## Design

### Open + index (`src/file.rs`)

`mmap` of the whole file (empty files are handled with an empty slice). Then one long-lived
indexer thread scans the mapping with `memchr` and appends to the index.

- **Index granularity: one `u64` per 64 lines** (`LINES_PER_BLOCK`). Resolving line *n* reads
  `starts[n/64]` and walks at most 63 newlines; memory for 1 GB / 6.5 M lines is **0.78 MB**
  instead of 52 MB for a per-line index.
- The indexer publishes `starts`/`total_lines`/`level counts` under one mutex every 1 MiB, so
  the UI can scroll everything that is already indexed. Reading a line below `total_lines` is
  always safe.
- The same pass classifies the level of each line from its first 160 bytes and accumulates the
  per-level counts shown on the filter chips (no separate counting pass).
- **Growth**: the thread is re-pointed at a fresh mapping via `set_data`. Before indexing the
  tail it rolls back the previously unterminated last line, so a growing file never shows
  duplicated line numbers. **Truncation/rotation** resets the index.
- Encoding is detected once from a 64 KiB sample: BOM, then a UTF-16 heuristic for BOM-less
  files, then UTF-8 validity → GBK. Decoding is per visible line (`Cow<str>`), never for the
  whole file.

### Rendering (`src/render.rs`, `src/main.rs`)

`ScrollArea::show_rows` gives only the visible row range. For each of those rows we slice the
mmap, decode it, run the highlight rules, turn the result into a single `LayoutJob`
(line-number gutter + styled runs + search-hit backgrounds + truncation note) and paint the
resulting galley.

- Galleys are cached in a 512-row FIFO keyed by `(cache epoch, line)`; the epoch is bumped when
  rules, file or result set change. Scrolling back over rows never re-shapes them.
- Lines longer than **8 KiB** are truncated for display with a `… (+N bytes not shown)` note,
  so one pathological line cannot stall a frame.
- Rows are uniform height (`font row height + 3`), which is what makes virtual scrolling exact.

### Search (`src/search.rs`)

One scanning thread per query, cancellable:

- line walk via `memchr` (no per-line allocation, no `String` for the file)
- literal case-sensitive: `memchr::memmem` (SIMD)
- literal case-insensitive: `memchr2` on the ASCII-folded first byte + `eq_ignore_ascii_case`
- regex: `regex::bytes` with `case_insensitive`, so invalid UTF-8 (GBK) cannot break a scan
- progress is published and the cancel flag polled every 1 MiB
- the same pass builds the visible-line list for the level chips, so "only matches" +
  level filter is one scan, not two

Follow-tail uses `notify`; on a modify event the file is re-mapped and the indexer continues
from the previous offset. Searches are *not* re-run automatically on append (the status shows
"file grew — results stale"), because re-scanning gigabytes on every append would be worse than
useless.

## Performance

Measured on the development machine: **i7-13700, 64 GB RAM, Windows, NVMe**.
File: `scripts/gen_log.py --size 1GB` → 1,073,741,824 bytes, **6,520,152 lines** (~165 B/line,
5 % ERROR/WARN, every 20 000th line is 12 KB).

| # | Metric | Target | Measured (median of 3) | Result |
|---|--------|--------|------------------------|--------|
| 1 | cold start → first interactive frame (real window) | < 1.5 s | **0.12–0.32 s** warm; 0.47 s on the first launch right after the build | pass |
| 2 | full index of 1 GB | < 6 s | **0.71 s** (0.65–0.89 s) | pass |
| 3 | literal search, 1 GB (`ERROR`, case-insensitive) | < 3 s | **0.94 s** (0.83–1.08 s) → 990 028 hits | pass |
| 3b | regex search, 1 GB (`\b(ERROR\|WARN)\b`) | progress + cancellable | **0.43 s** (0.38–0.53 s) → 1 392 360 hits | pass |
| 4 | peak memory | < 400 MB | **50 MB private commit** (app allocations); 1 063 MB working set, of which ~1 024 MB is the mmap'd file | see note |
| 5 | scrolling 10 000 rows | no visible stutter | p50 **7.0 ms**, p95 **8–12 ms**, max **15.4 ms** per frame; 250/250 frames under 16.7 ms (60 fps) | pass |

Extras printed by `--bench`:

- `open (mmap)` — 0.1 ms
- `first screen` — 12–17 ms to decode + highlight + lay out the first 60 rows through the real render
  path (headless egui context, no GPU/window)
- `index check` — **101 877 blocks × 64 lines verified, 0 mismatches**: every sparse block boundary
  is checked to be strictly increasing and to span exactly 64 lines. This is the guard that would
  catch a misaligned block table (a bug this check did catch during development: a duplicate
  `starts[0]` entry shifted every block after the first publish, so high line numbers showed the
  wrong text — see `tests/index.rs::block_offsets_stay_aligned_across_publish_boundaries`).

Memory note (not a metric change): the working set includes every mmap page that was touched, which
is why a 1 GB file at the end of an index+search run shows ~1 063 MB of "RSS" — those pages are
reclaimable page cache, not app allocations. The number that corresponds to the "< 400 MB" intent
(index in RAM plus everything else the process owns) is the private commit: **~50 MB**, of which the
line index is 0.78 MB and the rest is dominated by the two search result vectors (990 k + 1.39 M
hits × 8 bytes) and the egui context with its font atlas and galley cache. Both numbers are printed
by `--bench` so the reader can judge without having to trust a single figure.

How the numbers were produced:

```sh
python scripts/gen_log.py --size 1GB --out D:/tmp/logsight-bench.log
./target/release/logsight.exe --bench D:/tmp/logsight-bench.log
./target/release/logsight.exe --bench-window D:/tmp/logsight-bench.log
./target/release/logsight.exe --bench-scroll D:/tmp/logsight-bench.log
rm D:/tmp/logsight-bench.log
```

`--bench` prints lines, mmap open time, index time, time to decode+highlight+lay out the first
60 rows (headless egui, no GPU), literal and regex search times with hit counts, and memory.
`--bench-window` opens a real window, prints `FIRST_FRAME_MS=` from process start to the first
painted frame, then closes. `--bench-scroll` drives a synthetic scroll through 10 000 rows at
40 rows/frame inside a real window and prints per-frame deltas — that path exercises exactly what a
user does: new rows appear, get decoded, highlighted, laid out once, then come from the galley cache.
The raw output of every run quoted above is in [`docs/bench.txt`](docs/bench.txt).

## Tests

```sh
cargo test
```

- `tests/index.rs` — offsets and line numbers, CRLF, final line without newline, empty file,
  blank lines, huge single line, 64-line block boundaries, partially built index
- `tests/encoding.rs` — UTF-8 (plain/BOM/multibyte), UTF-16LE, UTF-16BE, GBK detection + decode
- `tests/search.rs` — literal, regex, case sensitivity, only-matching ∩ level filter,
  cancellation, progress, invalid regex
- `tests/levels.rs` — keyword classification for all levels and real formats, prefix limit,
  counts/labels
- inline `#[cfg(test)]` unit tests in `file.rs`, `search.rs`, `highlight.rs`, `render.rs`

## Known limitations

- **No horizontal scrolling.** Rows wider than the window are clipped (and long lines are
  truncated at 8 KiB). Deliberate: horizontal virtualisation would need per-line width
  measurement of the whole file.
- **No minimap, no editing, no wrap-long-lines** (out of scope for v1).
- Follow-tail does not auto-rerun an active search/filter; the status bar marks results stale
  until the query or a filter changes.
- `bold` is rendered as a brightened colour, not a bolder face: egui's bundled monospace has no
  bold variant and no bold font file is shipped.
- Level classification only looks at the first 160 bytes of a line, so a format that puts the
  level at the very end of a long line is counted as OTHER.
- Encoding detection is heuristic: a GBK file whose bytes happen to be valid UTF-8 will be shown
  as UTF-8. UTF-16 without a BOM is detected from NUL-byte density.
- For UTF-16/GBK files, in-line search highlighting works on the decoded UTF-8 text while the
  search itself scans raw bytes; a GBK match can therefore be reported on a line but not
  highlighted at the exact byte offset.
- The memory mapped file counts towards the process working set (see the memory note above).
- `panic = "abort"` is used for release builds; a panic kills the process instead of unwinding.
