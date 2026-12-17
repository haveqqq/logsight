<p align="center">
  <img src="assets/logo.svg" width="96" height="96" alt="LogSight logo">
</p>

<h1 align="center">LogSight</h1>

<p align="center">
  A fast, read-only log viewer for 1 GB+ files — Rust + egui, single executable.
</p>

<p align="center">
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-blue"></a>
  <a href="https://github.com/haveqqq/logsight/releases"><img alt="Platform" src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-lightgrey"></a>
  <img alt="Rust" src="https://img.shields.io/badge/rust-1.88%2B-orange">
</p>

<p align="center">
  <a href="README.md">简体中文</a> | English | <a href="README.zh-TW.md">繁體中文</a> | <a href="README.ja.md">日本語</a> | <a href="README.ko.md">한국어</a> | <a href="README.de.md">Deutsch</a>
</p>
It borrows only the "big file + log colouring" half of something like EmEditor — it is a
viewer, not an editor.

- **mmap open** — the file is never read into memory; first frame is up in ~0.3–0.5 s
- **sparse line index** built in the background while you can already scroll
- only visible rows are decoded, highlighted and laid out (galley cache, no re-shaping)
- level filters with counts, literal/regex search, "only matching lines", follow-tail
- syslog / logback / Python / JSONL highlighting, `logsight.toml` for extra rules
- single executable, no runtime dependencies
- **horizontal scrolling + right sidebar** — rows never wrap and the line-number gutter stays fixed;
  Shift+wheel, ←/→ and Home/End scroll sideways, and the on-screen cutoff for long lines is 32 KiB;
  click any row to read its **full text** in the right sidebar (selectable, copyable, Esc closes)
- **density map** in that sidebar — one vertical strip for the whole file, coloured by where
  ERROR/WARN/INFO pile up; click or drag it to jump, the visible range is marked, and the level
  counts underneath filter exactly like the top bar (`Ctrl+]` toggles the sidebar, drag its edge to resize)
- **search navigation and go-to-line** — with search hits, `F3` / `Shift+F3` step through them with
  wrap-around (the status bar shows match k / N and the view scrolls to the row and hit column);
  `Ctrl+G` or clicking the status-bar line number opens a jump-to-line box (`Enter` jumps, `Esc` cancels)
- **side-by-side log diff** — `logsight a.log b.log` compares the two files line by line: hashed
  lines, trimmed common prefix/suffix, Myers on the differing middle; two virtual-scrolled panes
  with their own line numbers, red removals, green additions and paired replacements; `+N / -M / =K`
  in the bar, `F7` / `Shift+F7` jump between differences, the status bar shows `diff k / K`
- **English / 简体中文 UI** — switches instantly, follows the system language by default, and
  takes community translations from a `locales/` folder next to the exe (no rebuild)
- **bundled Noto Sans Mono CJK SC** (OFL 1.1): Latin, Cyrillic, Chinese, Japanese and Korean
  logs render without tofu boxes and stay column-aligned
- encoding detection with a manual override: UTF-8, UTF-16LE/BE, GBK, Big5, Shift_JIS,
  Windows-1252; invalid bytes become `U+FFFD` instead of dropping a line

- **Drag-and-drop open + .log association (Windows)** — drop a log onto the window and it opens through the same path as `Ctrl+O`; a multi-file drop opens only the first with a status-bar hint, and a folder gets a clear notice; on Windows the top bar has an "associate .log files (this user)" switch that writes `HKCU\Software\Classes` once and undoes it on the next click (user scope only, current default handler untouched)

## Screenshots

Real screenshots of the release build on a demo log (INFO/WARN/ERROR/DEBUG, JSONL, and one 6 KB line):

| Main window | Line detail |
|---|---|
| ![English main window](docs/screenshots/main-en.png) | ![Line detail panel](docs/screenshots/detail-en.png) |
| Level colours, filter bar, right sidebar on the density map | A clicked 6 KB line, full text in the sidebar's detail tab |

Chinese UI, the follow-tail “N new lines” button, and a JSONL line with its fields: [main-zh.png](docs/screenshots/main-zh.png),
Chinese UI, the follow-tail “N new lines” button, and a JSONL line with its fields: [main-zh.png](docs/screenshots/main-zh.png),
[follow-zh.png](docs/screenshots/follow-zh.png), [detail-json-zh.png](docs/screenshots/detail-json-zh.png).

Drag-and-drop open and the Windows association (this user only): dropping a `.log` opens it through the same path as `Ctrl+O`; the top-bar ".log association" switch writes `HKCU\Software\Classes` once and removes it on the next click (state after the undo: [assoc-off-zh.png](docs/screenshots/assoc-off-zh.png)).

| Association written | A dropped .log file opened |
|---|---|
| ![Association switch](docs/screenshots/assoc-on-zh.png) | ![Opened by dropping](docs/screenshots/drop-open-zh.png) |

## Build

```sh
cargo build --release
./target/release/logsight.exe            # Windows
./target/release/logsight                # macOS / Linux
```

Artifact: `target/release/logsight.exe` (~24 MB, of which ~15.1 MB is the embedded CJK font).
Requires Rust 1.95+ (edition 2021). Windows is the primary target; the code has no
Windows-only logic except the RSS probe, which has a Linux fallback and degrades to "n/a"
elsewhere.

## Run

```sh
logsight big.log                       # open the viewer
logsight a.log b.log                   # side-by-side diff view
logsight a.log --bench-diff b.log      # headless diff benchmark (hash + diff timings, memory)
logsight --toml rules.toml big.log     # extra highlight rules
logsight --lang zh-CN big.log          # force the UI language (auto | en | zh-CN | zh-TW | ja | ko | de | en-XA)
logsight --follow app.log              # start in follow-tail mode
logsight --bench big.log               # headless benchmark (index/search/memory)
logsight --bench-window big.log        # measure real cold start, print, exit
logsight --bench-scroll big.log        # scroll 10 000 rows, print frame timings, exit
```

You can also drop a file onto the window, or use **Open**. A single dropped file takes exactly the `Ctrl+O` path (same encoding detection, indexer and error notices); dropping several files opens only the first and says "one file at a time" in the status bar; dropping a folder or a path that is missing or unreadable opens nothing and explains why in the notice line. Where the platform reports a drag hovering the window, it shows "release to open".

On Windows the top bar also has an "associate .log files (this user)" switch: it writes only `HKCU\Software\Classes` (a `LogSight.log` ProgID plus a `.log\OpenWithProgids` entry), never `HKLM`, and never changes your existing default handler; clicking it again removes those entries and reports whether the registry is back to its previous state.

Two positional paths open the **diff view** (`logsight a.log b.log`). The comparison runs on a
worker thread (the bar shows `comparing files…`, then `+N / -M / =K`) and the window switches to
the side-by-side panes. The existing flags keep their single-file meaning: `--bench`,
`--bench-window` and `--bench-scroll` ignore a second path, `--follow` with two files only shows a
notice (follow-tail does not apply to two static snapshots), and `--goto` / `--sidebar` are
single-file options. Inside the diff view **Single view** (or `Ctrl+O`, or dropping a file) leaves
the diff and opens the first file on its own.

`logsight.toml` is picked up automatically from next to the exe, then from the current
directory (override with `--toml`); see `logsight.toml.example`.

## Languages

| | |
|---|---|
| shipped | English (`en`), Simplified Chinese (`zh-CN`), Traditional Chinese (`zh-TW`), Japanese (`ja`), Korean (`ko`), German (`de`) |
| setting | `language` in `logsight.toml`, `--lang` on the command line, or the **language** dropdown in the top bar (applied immediately, no restart) |
| `auto` | follows the OS UI language (`sys-locale`), falling back to `en` |
| extra locales | drop `de.yml` (or `.yaml` / `.json` / `.toml`) into `locales/` next to the exe; it overrides the embedded strings per key, and any key you leave out falls back to English |

Log content is never translated — only the interface.

To see which strings are still hardcoded, run with `--lang en-XA`: every translated label
becomes `[!!key!!]`, so anything that still reads like English is missing from the catalogue.

## UI

| Area | Contents |
|------|----------|
| top bar | Open · file name + size · search box · `Aa` (case) · `.*` (regex) · only matches · follow · reload rules · sidebar toggle · **language** · **encoding** · **.log association** (Windows, this user) |
| filter bar | `all` + `ERROR / WARN / INFO / DEBUG / TRACE / OTHER` chips with line counts, rule errors, notices |
| main area | line numbers (fixed while the content scrolls sideways) + virtual scroll; level colours; timestamps grey; JSON keys/strings/numbers coloured; ERROR rows have a dark red background and a red bar on the left; horizontal scroll bar at the bottom |
| right sidebar · map | a vertical density strip of the whole file (ERROR/WARN/INFO colours), a click or drag jumps to that line, the visible range is outlined; the level counts underneath toggle the same filter as the top bar; a narrow window (< 900 px) starts with the sidebar collapsed, and it is persisted with its tab and width |
| right sidebar · detail | clicking any row shows the full line (wrapped, selectable, copyable) with `copy` / `close`; a valid JSON line also lists its fields (`key / value`, nested values as compact JSON, each field copyable in full); `Esc` closes it, clicking the same row toggles |
| go-to-line box | `Ctrl+G` or click the line number in the status bar; type a line in 1..=total lines, `Enter` jumps and selects it, `Esc` cancels; numbers past the end clamp to the last line, while 0, negative and non-numeric input keeps the box open with a hint |
| status bar | current line (click to jump to a line) / visible rows · encoding + `auto-detected`/`manual` · index progress or index time · match count + current match k / N + scan time · working set / private memory |
| diff view | `logsight a.log b.log` (side-by-side only). Top bar: **Single view**, both file names + sizes, `+added` (right file) / `-removed` (left file) / `=identical`, `◀` / `▶` difference buttons, language dropdown. Body: two panes split in half, each with its own line-number gutter — removed lines tinted red on the left, added lines tinted green on the right, replacements paired row by row (rows past the shorter side are plain inserts/deletes), equal rows aligned; only visible rows are decoded and laid out; text is clipped at the pane edge (no horizontal scrolling) and there is no detail panel. Status bar: `diff k / K`, the comparison time, and the F7 hint |

Shortcuts: `Ctrl+O` open · `Ctrl+F` focus search · `F3` next match · `Shift+F3` previous match · `Ctrl+G` go to line · `Ctrl+R` reload rules · `Ctrl+]` toggle the right sidebar · `Esc` close detail / clear search.
In the diff view: `F7` next difference · `Shift+F7` previous difference · `Ctrl+O` open (leaves the diff) · `Ctrl+R` reload rules. Differences wrap around; `diff k / K` counts from 1 and `diff 0 / K` means the view is still above the first difference.
`↑/↓` and `PageUp/PageDown` scroll vertically; `←/→`, `Home/End` and `Shift+wheel` scroll sideways (the line-number gutter stays put).

Typing in the search box triggers a debounce-free scan of the whole file; while it runs the
status bar shows progress and the result replaces the previous one (the previous scan is
cancelled). With **only matches** off, matching lines stay where they are and the hits are
highlighted in place.

When the search has hits, `F3` / `Shift+F3` step forward / backward through the matching lines
with wrap-around, select the hit row, scroll it into view and scroll sideways to the hit column;
the status bar shows `match k / N`. Changing the search or a truncated/rotated file resets the
hit position; pressing `F3` with no query, no matches or while scanning only shows a notice.
`Ctrl+G` (or click the status bar line number) opens a go-to-line box: line numbers are 1-based,
`Enter` jumps to and selects the line; numbers past the end clamp to the last line, while 0,
negative and non-numeric input keeps the box open with a hint; `Esc` only closes the box.

## Configuration

```toml
# logsight.toml — one file for settings and highlight rules
language = "auto"        # auto | en | zh-CN | zh-TW | ja | ko | de | any locale in locales/

# user rules are applied before the built-in ones, so they win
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
- Encoding is detected once from a 64 KiB sample, in this order: **BOM** (UTF-8 / UTF-16LE / UTF-16BE)
  → **NUL-density UTF-16** (a BOM-less UTF-16 ASCII log is byte-valid UTF-8 full of NULs, so
  this check has to run before the UTF-8 one) → **UTF-8** validity over whole lines, tolerating a
  couple of damaged bytes (a UTF-8 log with one corrupt byte must not be re-labelled as a legacy
  code page and turn into mojibake) → **`chardetng`** (GBK/GB18030, Big5, Shift_JIS, Latin-1 …) →
  **UTF-8 lossy** as the last resort. Decoding is per visible line (`Cow<str>`), never for the whole
  file.
- The **encoding dropdown** overrides the guess for the current file. Re-decoding is free because
  the index stores byte offsets; only a change of newline width (UTF-16 ↔ everything else)
  invalidates line boundaries, and only then is the index rebuilt. The status bar always says which
  encoding is in use and whether it was detected or chosen.

### Rendering (`src/render.rs`, `src/main.rs`)

`ScrollArea::show_rows` gives only the visible row range. For each of those rows we slice the
mmap, decode it, run the highlight rules, turn the result into a single `LayoutJob`
(line-number gutter + styled runs + search-hit backgrounds + truncation note) and paint the
resulting galley.

- Galleys are cached in a 512-row FIFO keyed by `(cache epoch, line)`; the epoch is bumped when
  rules, file or result set change. Scrolling back over rows never re-shapes them.
- Lines longer than **32 KiB** are truncated for display with a `… (+N bytes not shown)` note,
  so one pathological line cannot stall a frame; the detail panel shows the full line.
- The gutter is painted separately from the row text: the text galley is positioned at
  `x - h_offset` while the numbers stay put, so horizontal scrolling never drags them along.
  The content width comes from the longest line's byte count recorded by the index
  (`max_line_len`), never from measuring every row.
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

### Diff (`src/diff.rs`, `src/main.rs`)

`logsight a.log b.log` compares two files line by line, never byte by byte:

- **scan** — each file is walked once with `find_nl` for the encoding's newline width, CR of a
  CRLF pair trimmed, and every line reduced to a 64-bit hash (`hash_line`: FNV-style over 8-byte
  chunks with the length mixed into the seed). The hash is taken over the *decoded* line text, so
  the same text in two encodings compares equal and a CRLF-vs-LF difference is not a difference.
  Each side keeps one `u64` start offset per line (8 bytes/line) for on-demand decoding; the hash
  vector is dropped as soon as the diff exists.
- **trim** — the common prefix and suffix are matched on the hash arrays (O(N), the usual case for
  real logs) and become one `Equal` hunk each. Pure appends and truncations stop here.
- **Myers** — the differing middle goes through Myers' O(ND) shortest-edit-script search on the
  hash slices, with the trace stored as per-`d` windows: `(D+1)² × 4` bytes instead of `2·D²`.
  Limits: `MAX_D = 2000` edits (≈ 16 MB trace, ≈ 4 M diagonal steps) and `MAX_STEPS = 200 000 000`
  comparisons. Exceeding either (or 10⁹ lines) does not fail: the middle becomes one `Replace`
  block and the diff is marked `degraded`, which the status bar says ("too many differences — the
  differing middle is shown as one block"). Prefix and suffix stay exact either way.
- **hunks** — the script is coalesced into `Equal { a, b, len }`, `Delete { a, len }`,
  `Insert { b, len }` and `Replace { a, b, del, ins }`; a run of deletes and inserts between two
  Equal runs becomes one `Replace` whichever order Myers produced them in. `Stats` (`+added /
  -removed / =equal`) is derived from the hunks.
- **rows** — `side_by_side_rows` maps hunks to visual rows: Equal/Delete/Insert take `len` rows,
  Replace takes `max(del, ins)` rows pairing `a + i` with `b + i` and leaving the shorter side
  blank (`row_at` reports the rows past the short side as plain Insert/Delete rows).
  `change_rows` lists the start row of every difference — what F7 steps through and what
  `diff k / K` counts (`current_change` maps the top visible row back to it).
- **view** — the body is one `ScrollArea::vertical().show_rows(...)`: only visible rows exist.
  Each side has its own `RowCache` keyed by line number, so scrolling back is a cache hit, and
  line text is decoded from the mmap on demand (same 32 KiB row cutoff as the single-file view).
  No per-line `String` is stored anywhere; the persistent cost is the two offset tables
  (8 bytes per line per file — 104 MB for two 1 GB / 6.5 M-line files).
- the comparison runs on a worker thread (`diff_files`) right after both files are mmapped, so the
  first frame shows `comparing files…` instead of blocking; `poll_diff` picks the result up.
  Leaving the diff drops both mappings and the doc.

### Internationalisation (`src/i18n.rs`, `locales/`)

`rust-i18n` embeds `locales/en.yml` and `locales/zh-CN.yml` at compile time (`i18n!("locales")`,
`fallback = "en"`), so the binary always has a complete catalogue. At startup a `locales/`
directory next to the exe is loaded on top, which is how a translation ships without a rebuild.

- every user-visible string is `i18n::tr("key")` or `i18n::tr_args("key", &[("name", value)])`;
  keys, not English sentences, are the lookup ids
- placeholders are named (`{count}`, `{path}`) and substituted by name, so a translation may move
  them around; there is no string concatenation anywhere in the UI
- lookup order per key: runtime override for the active locale → runtime override `en` → embedded
  locale → embedded `en`. A key that exists nowhere renders as itself, never as a panic
- resolution order for the locale: `language` setting (`logsight.toml` / `--lang` / dropdown) →
  system language via `sys-locale` → `en`. Regional tags are matched by primary subtag
  (`zh-Hant-TW` → `zh-CN`)
- switching a language takes effect on the next frame; only the row-galley cache is dropped
  (the "N bytes not shown" note is translated and lives inside a cached galley)
- `--lang en-XA` is a pseudo-locale: every string becomes `[!!key!!]`, which exposes any label
  that is still hardcoded

### Fonts (`src/fonts.rs`, `assets/fonts/`)

Two faces, both resolved at startup:

- **Log text** — Noto Sans Mono CJK SC **Medium** (OFL 1.1, `assets/fonts/LICENSE`), embedded with
  `include_bytes!` and registered first in the monospace family. A half-width Latin/Cyrillic
  advance is exactly half the full-width CJK advance, so columns still line up when a line mixes
  scripts. Upstream ships this family as Regular and Bold only, so the bundled file is the
  `wght=500` instance of the variable font: one step heavier than Regular, same outlines and
  metrics.
- **UI text** — the platform's proportional CJK sans. Windows tries Microsoft YaHei
  (`C:\Windows\Fonts\msyh.ttc`, face 0), then `msyhl.ttc`, then `simhei.ttf`; macOS tries PingFang,
  then STHeiti; Linux tries `NotoSansCJK-Regular.ttc` under `/usr/share/fonts/...`. The file is read
  at startup together with its collection index, so TTCs work. **No system font is installed or
  bundled**: when none of the candidate paths can be read the UI falls back to the embedded
  monospace face and still renders. The code only probes paths, it never writes a font.
- Both families keep egui's built-in fonts behind them as fallbacks (symbols, emoji, anything the
  two faces above do not cover).

Text is one point larger than egui's defaults (body 13 → 14, small 9 → 10, heading 18 → 19); log
rows use 14 pt and their height comes from the face's metrics, never from a constant, so virtual
scrolling stays exact.

Cost: the embedded font is ~15.1 MB of the executable — the heavier weight does not change that.
The system UI font adds nothing to the binary; the trade-off is that a machine without a system CJK
sans gets a monospaced UI (see the size note below).

## Performance

Measured on the development machine: **i7-13700, 64 GB RAM, Windows, NVMe**.
File: `scripts/gen_log.py --size 1GB` → 1,073,741,824 bytes, **6,520,152 lines** (~165 B/line,
5 % ERROR/WARN, every 20 000th line is 12 KB).

| # | Metric | Target | Measured (median of 3) | Result |
|---|--------|--------|------------------------|--------|
| 1 | cold start → first interactive frame (real window, font load included) | < 1.5 s | **0.115 s** (0.112–0.116 s; v1: 0.19–0.32 s) | pass |
| 2 | full index of 1 GB | < 6 s | **0.44 s** (0.438–0.440 s; v1: 0.80–0.85 s) | pass |
| 3 | literal search, 1 GB (`ERROR`, case-insensitive) | < 3 s | **0.64 s** (0.634–0.655 s; v1: 1.04–1.05 s) → 990 028 hits | pass |
| 3b | regex search, 1 GB (`\b(ERROR\|WARN)\b`) | progress + cancellable | **0.28 s** (0.283–0.291 s; v1: 0.46–0.53 s) → 1 392 360 hits | pass |
| 4 | peak memory | < 400 MB | **49 MB private commit** (v1: 49 MB); 1 063 MB working set, of which ~1 024 MB is the mmap'd file | see note |
| 5 | scrolling 10 000 rows | no visible stutter | p50 **6.98 ms**, p95 **7.3 ms**, max **13.9 ms** per frame (v1: p50 7.0, p95 8–12, max 15.4); 5 208 rows/s | pass |
| 6 | release executable | ≤ 30 MB | **23.6 MB** (24 758 784 bytes; v1: 7.2 MB) — 15.1 MB of it is the embedded CJK font | pass |

The numbers above are from the i18n/encoding build and are compared against the v1 record in
[`docs/bench.txt`](docs/bench.txt) on the same machine and the same 1 GB file: every re-measured
path is at or below the v1 figure, so the "no performance regression (±15 %)" budget is not
consumed. The one real cost of this change is the executable size: 15.1 MB of font buys
CJK/Cyrillic coverage without depending on system fonts.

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

### Diff

`logsight a.log --bench-diff b.log` on the same machine (release build, 2026-12-16), logs from
`scripts/gen_log.py` and a copy with a handful of edits. Ranges are min–max of three runs:

| Case | Lines (a / b) | Scan (hash) a / b | Myers | Total | Peak private commit |
|------|---------------|-------------------|-------|-------|---------------------|
| 100 MB vs 100 MB, 5 inserted + 10 replaced + 3 deleted + 2 appended lines in 7 places | 636 629 / 636 633 | 72.7–74.3 ms / 72.4–73.3 ms | 0.7–0.8 ms | 161.1–163.1 ms | 46.1–46.6 MB |
| 1 GB vs 1 GB, 1 replaced + 3 inserted + 2 deleted + 1 appended line in 4 places | 6 520 152 / 6 520 154 | 739.0–753.8 ms / 740.3–743.4 ms | 6.2–6.9 ms | 1 510.7–1 603.7 ms | 302.7–303.2 MB |
| 100 MB vs 100 MB, completely different (`--seed 43`) | 636 629 / 636 824 | 72.8–73.7 ms / 72.1–72.9 ms | 9.0–9.6 ms (degraded: one Replace block) | 174.4–175.6 ms | 57.1 MB |

The scan dominates: it is 8 bytes of start offset plus 8 bytes of hash per line, and everything
else is integer hash comparisons. The 1 GB pair peaks at ~303 MB private commit (two 6.5 M-line
hash vectors plus the offset tables during the scan; the hashes are freed before the window
opens) and still finishes in 1.6 s — 1 GB files are usable for diffing as long as that memory is
acceptable. `--bench-diff` also lays out the first 60 side-by-side rows through the real draw path
in a headless egui context: 7.5–7.8 ms for the 100 MB pair. The raw output of the diff runs is at
the end of [`docs/bench.txt`](docs/bench.txt).

## Tests

```sh
cargo test
```

- `tests/index.rs` — offsets and line numbers, CRLF, final line without newline, empty file,
  blank lines, huge single line, 64-line block boundaries, partially built index
- `tests/encoding.rs` — UTF-8 (plain/BOM/multibyte), UTF-16LE, UTF-16BE, GBK detection + decode
- `tests/encoding_fixtures.rs` — generated-in-memory fixtures for every supported encoding
  (UTF-8 ± BOM, UTF-16LE/BE ± BOM, GBK, Big5, Shift_JIS, Windows-1252), mixed-script UTF-8,
  invalid bytes → `U+FFFD`, a multi-byte character cut at a line boundary, a sample cut inside a
  character, manual override re-decoding without an index rebuild, and "no encoding panics on
  arbitrary bytes"
- `tests/i18n.rs` — en/zh-CN key sets must match exactly, placeholder sets must match per key,
  every key must resolve in every locale (never fall through to the key itself), the `en-XA`
  pseudo-locale, per-key fallback to English for a partial community translation, language
  resolution order, and `logsight.toml` settings round-trip
- `tests/search.rs` — literal, regex, case sensitivity, only-matching ∩ level filter,
  cancellation, progress, invalid regex
- `tests/levels.rs` — keyword classification for all levels and real formats, prefix limit,
  counts/labels
- `tests/hscroll.rs` — the horizontal-scrolling wiring: content wider than the viewport,
  shift+wheel moves only the x axis, a plain wheel only the y axis
- `tests/diff.rs` — identical files, pure insert / delete, replace (equal and unequal line counts),
  empty files, prefix/suffix trimming, multiple hunks, hash sensitivity, the Myers edit cap and
  its degrade-to-Replace path (with and without a trimmed prefix/suffix), row mapping
  (`side_by_side_rows`, `row_at`, `change_rows`, `current_change`), `scan_lines` / `line_bytes`
  (CRLF, no trailing newline, blank lines), 100 000-line mostly-equal and 80 000-line
  all-different inputs, and a 300-case deterministic random-edit sweep (hunks replay both files,
  rows show every line exactly once in order)
- inline `#[cfg(test)]` unit tests in `detail.rs` (open/close/toggle, a very long line stays
  complete, invalid bytes become `U+FFFD`), `file.rs` (longest-line statistic), `search.rs`,
  `highlight.rs`, `render.rs` (content-width estimate, horizontal offset clamp),
  `i18n.rs` (placeholder substitution, locale matching, pseudo-locale), `config.rs`
  (settings read/write keeps rule comments) and `fonts.rs` (the bundled font has CJK, Cyrillic and
  Latin glyphs, and a full-width CJK glyph is exactly two Latin cells wide)

## Adding a language

1. Copy `locales/en.yml` to `locales/<tag>.yml` (BCP 47: `de`, `pt-BR`, `zh-TW` …). The
   `_version: 1` line and the key names stay as they are; translate only the values.
2. Keep every `{placeholder}` that appears in the English value — the same name, any position.
   `cargo test --test i18n` compares placeholder sets per key.
3. Either rebuild with the file in `locales/` (it gets embedded), or drop the finished file into
   a `locales/` folder next to `logsight.exe` and pick the language in the top bar. Runtime files
   override the embedded ones key by key; anything you leave out falls back to English.
4. Run `cargo test --test i18n` — it fails if a key is missing, extra, or has a mismatched
   placeholder set. See [CONTRIBUTING.md](CONTRIBUTING.md) for the full flow.

To find strings that are not in the catalogue yet, run `logsight --lang en-XA`: every translated
label is replaced by `[!!key!!]`, so any remaining readable English is a hardcoded string.

## Known limitations

- **The association registers "Open with", not a default app**: after the switch writes `HKCU\Software\Classes`, `.log` still opens with your current handler; making a double-click use LogSight is a deliberate choice in Windows itself. Explorer may need a refreshed window before the new "Open with" entry appears. The hover hint depends on the platform reporting drag hover; Windows delivers `WM_DROPFILES` at drop time, so that hint never shows there.
- **The diff view is side-by-side only** (no unified mode), does not scroll sideways (long lines
  are clipped at the pane edge), and has no search, level filter or detail panel. It compares a
  snapshot: follow-tail, `--goto` and `--sidebar` do not apply to it, and the only way back to the
  single-file view is **Single view** (which opens the first file), `Ctrl+O`, or dropping a file.
  Every difference is shown as `Delete`/`Insert`/`Replace` — there is no intra-line (character)
  highlighting.
- **Diff limits.** Lines are compared by 64-bit hash, so a hash collision would show two
  different lines as equal (probability ≈ n²/2⁶⁵). When the edit distance exceeds 2 000 or the
  search passes 2·10⁸ comparisons, the differing middle is shown as one `Replace` block and the
  status bar flags it as degraded. Memory is linear in lines: 8 bytes per line per file for the
  offset tables plus 8 bytes per line for the hashes during the comparison (two 1 GB /
  6.5 M-line logs peak at ~303 MB private commit; above 10⁹ lines the diff degrades immediately)
  — a 1 GB file is fine, a machine with little free RAM is the real limit.
- **The horizontal scroll range is an estimate.** Indexing records the longest line's byte count
  and the view treats one byte as one monospace cell; CJK lines are overestimated, which only costs
  a little empty space on the right and never hides the end of a line. Text past 32 KiB of a row is
  not laid out (a `+N bytes` note replaces it); the detail panel is never truncated.
- **No minimap, no editing, no wrap-long-lines** (out of scope for v1).
- Follow-tail does not auto-rerun an active search/filter; the status bar marks results stale
  until the query or a filter changes.
- `bold` is rendered as a brightened colour, not a bolder face: the bundled font ships at Medium
  weight only (no Bold), so there is no second weight to switch to.
- Level classification only looks at the first 160 bytes of a line, so a format that puts the
  level at the very end of a long line is counted as OTHER.
- Encoding detection is heuristic: a GBK file whose bytes happen to be valid UTF-8 is shown as
  UTF-8, and a very short sample can be ambiguous. The encoding dropdown overrides the guess for
  the current file without touching the index (except when the newline width changes).
- For UTF-16/GBK/Big5/Shift_JIS files, in-line search highlighting works on the decoded UTF-8 text
  while the search itself scans raw bytes; a CJK match can therefore be reported on a line but not
  highlighted at the exact byte offset. Searching for CJK text inside a legacy-encoded file only
  matches if the query bytes equal the file's bytes (UTF-8 query vs GBK file does not match).
- The embedded face is Noto Sans Mono CJK SC Medium only (the UI additionally prefers the system
  proportional face). Arabic/Hebrew render with the right glyphs but **no bidi reordering** (egui
  lays text out left to right), and Thai/Devanagari may be missing glyphs entirely; both fall back
  to egui's fonts or to tofu.
- The translation catalogue is small and hand-written; `zh-CN` is the only translated locale, and
  new UI strings must be added to both files (the key-alignment test enforces it).
- Two-thirds of the executable is the embedded CJK font, which is the price of "no missing glyphs".
  Log text never depends on system fonts; the UI face does, falling back to the embedded monospace
  when the platform has none.
- The memory mapped file counts towards the process working set (see the memory note above).
- `panic = "abort"` is used for release builds; a panic kills the process instead of unwinding.
