//! LogSight — a fast, read-only viewer for very large log files.
//!
//! Startup path: mmap the file, spawn one indexer thread, show the first frame.
//! Everything expensive (indexing, searching) happens off the UI thread and is
//! cancellable; the UI only ever touches the rows that are actually visible.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use clap::Parser;
use eframe::egui;

#[cfg(windows)]
use logsight::assoc;
use logsight::detail::{self, DetailState};
use logsight::diff::{self, DiffDoc, RowKind};
use logsight::drop;
use logsight::file::{self, Encoding, Indexer, LineIndex, Refresh, Source};
use logsight::follow::FollowState;
use logsight::highlight::RuleSet;
use logsight::levels::{self, Level, COUNT};
use logsight::nav;
use logsight::render::{self, palette, RowCache, RowSpec};
use logsight::search::{Matcher, Query, ScanCtl};
use logsight::sidebar::{self, Tab};
use logsight::{config, fonts, i18n};

#[derive(Parser, Debug)]
#[command(
    name = "logsight",
    version,
    about = "Fast read-only viewer for very large log files"
)]
struct Cli {
    /// Log file to open; a second path opens the side-by-side diff view
    #[arg(value_name = "FILE_A")]
    file: Option<PathBuf>,

    /// Second log file: compare it with the first one (`logsight a.log b.log`)
    #[arg(value_name = "FILE_B")]
    file2: Option<PathBuf>,

    /// Headless diff benchmark: compares the positional file with this one
    #[arg(long, value_name = "FILE")]
    bench_diff: Option<PathBuf>,

    /// Headless benchmark: prints lines, index time, search times and peak RSS
    #[arg(long, value_name = "FILE")]
    bench: Option<PathBuf>,

    /// Open a real window, print time-to-first-frame, then exit
    #[arg(long, value_name = "FILE")]
    bench_window: Option<PathBuf>,

    /// Highlight rules file (default: logsight.toml beside the exe or in cwd)
    #[arg(long, value_name = "FILE")]
    toml: Option<PathBuf>,

    /// Start with follow-tail enabled
    #[arg(long)]
    follow: bool,

    /// UI language: auto (system), en, zh-CN, or en-XA (pseudo-locale, testing)
    #[arg(long, value_name = "LANG")]
    lang: Option<String>,

    /// Show the right sidebar on this tab: map or detail
    #[arg(long, value_name = "TAB")]
    sidebar: Option<String>,

    /// Select and scroll to this line (1-based) once the index reaches it
    #[arg(long, value_name = "LINE")]
    goto: Option<usize>,

    /// Open a window, scroll 10 000 rows, print frame timings, then exit
    #[arg(long)]
    bench_scroll: bool,
}

fn main() {
    let t0 = Instant::now();
    let cli = Cli::parse();

    // Translations: embedded catalogue first, then an optional `locales/`
    // directory next to the exe so a community translation needs no rebuild.
    if let Some(dir) = locales_override_dir() {
        i18n::load_overrides(&dir);
    }
    let config_path = cli.toml.clone().or_else(config::find_existing);
    let language = cli
        .lang
        .clone()
        .unwrap_or_else(|| config::load_language(config_path.as_deref()));
    i18n::set_language(&language);

    if let Some(path) = &cli.bench {
        match run_bench(path) {
            Ok(()) => {}
            Err(e) => {
                eprintln!("logsight: bench failed: {e}");
                std::process::exit(1);
            }
        }
        return;
    }

    if let Some(b) = &cli.bench_diff {
        let Some(a) = &cli.file else {
            eprintln!("logsight: --bench-diff needs two files: logsight a.log --bench-diff b.log");
            std::process::exit(2);
        };
        match run_bench_diff(a, b) {
            Ok(()) => {}
            Err(e) => {
                eprintln!("logsight: diff bench failed: {e}");
                std::process::exit(1);
            }
        }
        return;
    }

    let rules = RuleSet::load(config_path.as_deref());

    let target = cli.bench_window.clone().or(cli.file.clone());
    let bench_window = cli.bench_window.is_some();
    // Two positional files open the diff view; the bench flags stay single-file.
    let diff_pair = match (&cli.file, &cli.file2) {
        (Some(a), Some(b)) if !bench_window && !cli.bench_scroll => Some((a.clone(), b.clone())),
        _ => None,
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([640.0, 360.0])
            .with_title("LogSight")
            .with_drag_and_drop(true),
        ..Default::default()
    };

    let settings_path = config::settings_path();
    let result = eframe::run_native(
        "LogSight",
        options,
        Box::new(move |cc| {
            fonts::install(&cc.egui_ctx);
            let mut app = App::new(
                cc,
                t0,
                rules,
                bench_window,
                language.clone(),
                settings_path.clone(),
            );
            app.install_dark_theme(&cc.egui_ctx);
            if let Some((a, b)) = diff_pair {
                app.open_diff(a, b);
            } else if let Some(path) = target.clone() {
                app.open(path);
            }
            if cli.follow {
                app.set_follow(true);
            }
            if let Some(tab) = cli.sidebar.as_deref().and_then(Tab::parse) {
                app.show_sidebar(tab);
            }
            if let Some(line) = cli.goto {
                app.goto(line);
            }
            if cli.bench_scroll {
                app.start_scroll_bench(10_000, 40);
            }
            Ok(Box::new(app))
        }),
    );
    if let Err(e) = result {
        eprintln!("logsight: {e}");
        std::process::exit(1);
    }
}

/// `locales/` beside the executable, if the user put one there.
fn locales_override_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?.join("locales");
    dir.is_dir().then_some(dir)
}

// ------------------------------------------------------------------- bench

fn fmt_mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
}

/// Self-check the sparse index: every block boundary must be strictly
/// increasing and span exactly `LINES_PER_BLOCK` lines. This is what catches a
/// misaligned block table (wrong line contents for high line numbers).
fn verify_blocks(data: &[u8], idx: &LineIndex, enc: logsight::file::Encoding) -> (usize, usize) {
    if enc.nl_width() != 1 {
        return (0, 0);
    }
    let mut bad = 0usize;
    let blocks = idx.starts.len();
    for b in 0..blocks.saturating_sub(1) {
        let a = idx.starts[b] as usize;
        let z = idx.starts[b + 1] as usize;
        if a >= z || z > data.len() {
            bad += 1;
            continue;
        }
        if memchr::Memchr::new(b'\n', &data[a..z]).count() != file::LINES_PER_BLOCK {
            bad += 1;
        }
    }
    (blocks.saturating_sub(1), bad)
}

fn run_bench(path: &PathBuf) -> Result<(), String> {
    let t_open = Instant::now();
    let src = Source::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let open_ms = t_open.elapsed().as_secs_f64() * 1000.0;

    let t_idx = Instant::now();
    let index = Mutex::new(LineIndex::new());
    file::index_range(&src.data, 0, src.len, src.enc, &index, &|| false);
    let index_ms = t_idx.elapsed().as_secs_f64() * 1000.0;
    let idx = index.into_inner().map_err(|_| "index poisoned")?;
    let lines = idx.total_lines;
    let blocks = idx.starts.len();

    // "first screen": decode + highlight + lay out the first 60 rows through
    // the real render path (headless egui context, no GPU/window).
    let rules = RuleSet::load(config::find_existing().as_deref());
    let (blocks_checked, blocks_bad) = verify_blocks(&src.data, &idx, src.enc);

    let t_first = Instant::now();
    let first_rows = bench_first_screen(&src, &rules, &idx, 60);
    let first_ms = t_first.elapsed().as_secs_f64() * 1000.0;

    let lit_q = Query::new("ERROR", false, false);
    let lit = Matcher::new(&lit_q)?;
    let t_lit = Instant::now();
    let ctl = ScanCtl::new(src.len);
    let lit_hits = logsight::search::search_lines(&src.data, src.enc, &lit, &ctl);
    let lit_ms = t_lit.elapsed().as_secs_f64() * 1000.0;

    let re_q = Query::new(r"\b(ERROR|WARN)\b", true, true);
    let re = Matcher::new(&re_q)?;
    let t_re = Instant::now();
    let ctl2 = ScanCtl::new(src.len);
    let re_hits = logsight::search::search_lines(&src.data, src.enc, &re, &ctl2);
    let re_ms = t_re.elapsed().as_secs_f64() * 1000.0;

    let ws_after_index = rss::current_mb();
    let peak = rss::peak_mb();
    let private_peak = rss::private_peak_mb();

    println!("LogSight bench");
    println!("  file            {}", path.display());
    println!("  size            {}", fmt_mb(src.len));
    println!("  encoding        {}", src.enc.name());
    println!("  lines           {lines}");
    println!("  open (mmap)     {open_ms:.1} ms");
    println!("  index complete  {index_ms:.1} ms  ({blocks} block offsets, {:.2} MB)", blocks as f64 * 8.0 / (1024.0 * 1024.0));
    println!(
        "  density map     {} blocks x 3 B = {:.2} MB (map buckets are derived from this)",
        idx.block_levels.len(),
        idx.block_levels.len() as f64 * 3.0 / (1024.0 * 1024.0)
    );
    println!("  first screen    {first_ms:.1} ms  ({first_rows} rows decoded+highlighted+laid out, headless)");
    println!("  index check     {blocks_checked} blocks x {} lines verified, {blocks_bad} mismatches", file::LINES_PER_BLOCK);
    println!(
        "  literal search  {lit_ms:.1} ms  \"ERROR\" -> {} hits",
        lit_hits.map(|v| v.len()).unwrap_or(0)
    );
    println!(
        "  regex search    {re_ms:.1} ms  \"\\b(ERROR|WARN)\\b\" -> {} hits",
        re_hits.map(|v| v.len()).unwrap_or(0)
    );
    let ws = |v: Option<f64>| v.map(|m| format!("{m:.1} MB")).unwrap_or_else(|| "n/a".into());
    println!("  working set     {} after index, {} peak (includes mmap'd file pages)", ws(ws_after_index), ws(peak));
    println!("  private commit  {} peak (the app's own allocations)", ws(private_peak));
    Ok(())
}

/// Headless diff benchmark: hash both files, diff the hashes, print the timings
/// and the summary a README number has to be reproducible from.
fn run_bench_diff(a: &PathBuf, b: &PathBuf) -> Result<(), String> {
    let t_all = Instant::now();
    let sa = Source::open(a).map_err(|e| format!("{}: {e}", a.display()))?;
    let sb = Source::open(b).map_err(|e| format!("{}: {e}", b.display()))?;

    let t = Instant::now();
    let (a_starts, a_hashes) = diff::scan_lines(&sa.data, sa.enc);
    let scan_a = t.elapsed().as_secs_f64() * 1000.0;
    let t = Instant::now();
    let (b_starts, b_hashes) = diff::scan_lines(&sb.data, sb.enc);
    let scan_b = t.elapsed().as_secs_f64() * 1000.0;

    let t = Instant::now();
    let d = diff::diff_hashes(&a_hashes, &b_hashes);
    let diff_ms = t.elapsed().as_secs_f64() * 1000.0;
    drop(a_hashes);
    drop(b_hashes);
    let doc = DiffDoc {
        a_starts,
        b_starts,
        a_enc: sa.enc,
        b_enc: sb.enc,
        diff: d,
    };
    let (segs, rows) = diff::side_by_side_rows(&doc.diff.hunks);

    // first screen of the diff view through the real draw path (headless egui)
    let rules = RuleSet::load(config::find_existing().as_deref());
    let t = Instant::now();
    let (first_rows, first_start) = bench_diff_screen(&sa, &sb, &doc, &segs, &rules, 60);
    let first_ms = t.elapsed().as_secs_f64() * 1000.0;
    let total = t_all.elapsed().as_secs_f64() * 1000.0;
    let peak = rss::private_peak_mb();

    println!("LogSight diff bench");
    println!(
        "  a               {}  ({} lines, {}, {})",
        a.display(),
        doc.a_starts.len(),
        fmt_mb(sa.len),
        sa.enc.name()
    );
    println!(
        "  b               {}  ({} lines, {}, {})",
        b.display(),
        doc.b_starts.len(),
        fmt_mb(sb.len),
        sb.enc.name()
    );
    println!("  scan a          {scan_a:.1} ms  (hash every line)");
    println!("  scan b          {scan_b:.1} ms  (hash every line)");
    println!(
        "  diff            {diff_ms:.1} ms  ({} hunks, {} segments, {} side-by-side rows, degraded: {})",
        doc.diff.hunks.len(),
        segs.len(),
        rows,
        doc.diff.degraded
    );
    println!(
        "  first screen    {first_ms:.1} ms  ({first_rows} side-by-side rows from row {first_start} laid out, headless)"
    );
    println!("  total           {total:.1} ms");
    println!(
        "  stats           +{} / -{} / ={}",
        doc.diff.stats.added, doc.diff.stats.removed, doc.diff.stats.equal
    );
    println!(
        "  private commit  {} peak",
        peak.map(|m| format!("{m:.1} MB"))
            .unwrap_or_else(|| "n/a".into())
    );
    Ok(())
}

/// First screen of the diff view, laid out through the real `draw_diff_row`
/// path in a headless egui context (no GPU/window), starting just above the
/// first difference so changed rows — backgrounds, paired lines — are covered
/// too. Returns (rows laid out, first row).
fn bench_diff_screen(
    sa: &Source,
    sb: &Source,
    doc: &DiffDoc,
    segs: &[diff::RowSeg],
    rules: &RuleSet,
    rows: usize,
) -> (usize, usize) {
    let ctx = egui::Context::default();
    let font = egui::FontId::monospace(fonts::LOG_FONT_SIZE);
    let char_w = ctx.fonts_mut(|f| f.glyph_width(&font, '0')).max(1.0);
    let mut cache_a = RowCache::default();
    let mut cache_b = RowCache::default();
    let total: usize = segs.last().map(|s| s.row_start + s.rows).unwrap_or(0);
    let changes = diff::change_rows(&doc.diff.hunks, segs);
    let start = changes
        .first()
        .map(|r| r.saturating_sub(2))
        .unwrap_or(0)
        .min(total.saturating_sub(rows));
    let num_a = digits(doc.a_starts.len());
    let num_b = digits(doc.b_starts.len());
    let mut laid = 0usize;
    let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for row in start..(start + rows).min(total) {
                let (rect, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 18.0),
                    egui::Sense::hover(),
                );
                if let Some(info) = diff::row_at(&doc.diff.hunks, segs, row) {
                    draw_diff_row(
                        ui,
                        rect,
                        &info,
                        doc,
                        &sa.data,
                        &sb.data,
                        rules,
                        &font,
                        char_w,
                        num_a,
                        num_b,
                        &mut cache_a,
                        &mut cache_b,
                    );
                    laid += 1;
                }
            }
        });
    });
    (laid, start)
}

fn bench_first_screen(src: &Source, rules: &RuleSet, idx: &LineIndex, rows: usize) -> usize {
    let ctx = egui::Context::default();
    let font = egui::FontId::monospace(fonts::LOG_FONT_SIZE);
    let mut cache = RowCache::default();
    let mut laid = 0usize;
    let mut matcher_spans: Vec<(usize, usize)> = Vec::new();
    let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for i in 0..rows {
                let Some((a, b)) = file::line_range(&src.data, idx, src.enc, i) else {
                    break;
                };
                let text = src.enc.decode(&src.data[a..b]);
                let (shown, omitted) = render::truncate_for_display(&text);
                let runs = rules.runs(shown);
                matcher_spans.clear();
                let galley = render::layout_row(
                    ui.ctx(),
                    &RowSpec {
                        line: i,
                        text: shown,
                        omitted,
                        runs: &runs,
                        rules,
                        matches: &matcher_spans,
                        font: font.clone(),
                        base_color: palette::TEXT,
                    },
                );
                cache.put(i, galley.clone());
                let (rect, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 16.0),
                    egui::Sense::hover(),
                );
                ui.painter().galley(rect.left_top(), galley, palette::TEXT);
                laid += 1;
            }
        });
    });
    laid
}

// --------------------------------------------------------------------- rss

mod rss {
    #[cfg(windows)]
    mod imp {
        use std::ffi::c_void;

        /// PROCESS_MEMORY_COUNTERS_EX. Both counters we care about:
        /// `PeakWorkingSetSize` (RSS incl. mmap'd file pages) and
        /// `PeakPagefileUsage` (peak private commit = the app's own memory).
        #[repr(C)]
        #[allow(non_snake_case)]
        struct ProcessMemoryCountersEx {
            cb: u32,
            PageFaultCount: u32,
            PeakWorkingSetSize: usize,
            WorkingSetSize: usize,
            QuotaPeakPagedPoolUsage: usize,
            QuotaPagedPoolUsage: usize,
            QuotaPeakNonPagedPoolUsage: usize,
            QuotaNonPagedPoolUsage: usize,
            PagefileUsage: usize,
            PeakPagefileUsage: usize,
            PrivateUsage: usize,
        }

        #[link(name = "kernel32")]
        extern "system" {
            fn K32GetProcessMemoryInfo(
                process: *mut c_void,
                counters: *mut ProcessMemoryCountersEx,
                cb: u32,
            ) -> i32;
            fn GetCurrentProcess() -> *mut c_void;
        }

        fn counters() -> Option<ProcessMemoryCountersEx> {
            let mut c = ProcessMemoryCountersEx {
                cb: std::mem::size_of::<ProcessMemoryCountersEx>() as u32,
                PageFaultCount: 0,
                PeakWorkingSetSize: 0,
                WorkingSetSize: 0,
                QuotaPeakPagedPoolUsage: 0,
                QuotaPagedPoolUsage: 0,
                QuotaPeakNonPagedPoolUsage: 0,
                QuotaNonPagedPoolUsage: 0,
                PagefileUsage: 0,
                PeakPagefileUsage: 0,
                PrivateUsage: 0,
            };
            // Safety: valid out-pointer with the documented `cb` size.
            let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) };
            (ok != 0).then_some(c)
        }

        pub fn peak_mb() -> Option<f64> {
            counters().map(|c| c.PeakWorkingSetSize as f64 / (1024.0 * 1024.0))
        }

        pub fn current_mb() -> Option<f64> {
            counters().map(|c| c.WorkingSetSize as f64 / (1024.0 * 1024.0))
        }

        pub fn private_peak_mb() -> Option<f64> {
            counters().map(|c| c.PeakPagefileUsage as f64 / (1024.0 * 1024.0))
        }

        pub fn private_mb() -> Option<f64> {
            counters().map(|c| c.PagefileUsage as f64 / (1024.0 * 1024.0))
        }
    }

    #[cfg(target_os = "linux")]
    mod imp {
        fn read(field: &str) -> Option<f64> {
            let s = std::fs::read_to_string("/proc/self/status").ok()?;
            for line in s.lines() {
                if let Some(rest) = line.strip_prefix(field) {
                    let kb: f64 = rest.trim().trim_end_matches("kB").trim().parse().ok()?;
                    return Some(kb / 1024.0);
                }
            }
            None
        }
        pub fn peak_mb() -> Option<f64> {
            read("VmHWM:")
        }
        pub fn current_mb() -> Option<f64> {
            read("VmRSS:")
        }
        /// Private (anonymous) resident memory: what the app itself allocated.
        pub fn private_peak_mb() -> Option<f64> {
            read("VmHWM:")
        }
        pub fn private_mb() -> Option<f64> {
            read("VmRSS:")
        }
    }

    #[cfg(not(any(windows, target_os = "linux")))]
    mod imp {
        pub fn peak_mb() -> Option<f64> {
            None
        }
        pub fn current_mb() -> Option<f64> {
            None
        }
        pub fn private_peak_mb() -> Option<f64> {
            None
        }
        pub fn private_mb() -> Option<f64> {
            None
        }
    }

    pub use imp::{current_mb, peak_mb, private_mb, private_peak_mb};
}

// --------------------------------------------------------------------- app

#[derive(Default)]
struct Ui {
    search: String,
    case_sensitive: bool,
    regex: bool,
    only_matching: bool,
    focus_search: bool,
    /// Ctrl+G "go to line" popup: open, typed text, focus request, last error.
    goto_open: bool,
    goto_input: String,
    goto_focus: bool,
    goto_error: Option<nav::GotoError>,
}

struct ScanJob {
    ctl: ScanCtl,
    out: Arc<Mutex<Option<Option<Vec<usize>>>>>,
    ms: Arc<AtomicU64>,
    _handle: JoinHandle<()>,
}

struct ScrollBench {
    rows_total: usize,
    rows_per_frame: usize,
    frame: usize,
    warmup: usize,
    dts: Vec<f32>,
    t0: Instant,
}

/// The side-by-side diff view: both files, the (background) comparison and the
/// scroll/navigation state of the visible rows.
struct DiffState {
    a: Source,
    b: Source,
    a_name: String,
    b_name: String,
    /// Written once by the diff thread; taken by [`App::poll_diff`].
    slot: Arc<Mutex<Option<(DiffDoc, u64)>>>,
    doc: Option<DiffDoc>,
    /// Visual-row ranges, one per hunk (`diff::side_by_side_rows`).
    segs: Vec<diff::RowSeg>,
    /// Start row of every difference; F7 / Shift+F7 step through these.
    change_rows: Vec<usize>,
    total_rows: usize,
    /// Index into `change_rows` of the difference being looked at.
    pos: Option<usize>,
    /// One-shot: scroll this visual row to the top of the viewport.
    scroll_jump: Option<usize>,
    /// Vertical offset seen on the previous frame, to tell a user scroll from
    /// the frame that applied our own jump.
    last_offset_y: f32,
    /// A jump was applied this frame: keep `pos` as the jump set it.
    jumped: bool,
    num_width_a: usize,
    num_width_b: usize,
    ms: Option<u64>,
    /// One galley cache per side: a line number means different text in each
    /// file, so the two must not share keys.
    cache_a: RowCache,
    cache_b: RowCache,
}

/// Snapshot of what the diff bars show. Owned so the bar closures can call
/// `&mut self` helpers (language switch, step) without holding a borrow.
struct DiffBar {
    a_name: String,
    b_name: String,
    a_tip: String,
    b_tip: String,
    a_size: String,
    b_size: String,
    stats: Option<diff::Stats>,
    degraded: bool,
    ms: Option<u64>,
    changes: usize,
    pos: Option<usize>,
}

/// Display name of a file: its file name, or the full path when there is none.
fn file_label(path: &std::path::Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.display().to_string())
}

/// Width in digits of a 1-based line count (at least 3, so the gutter does not
/// jump around for tiny files).
fn digits(n: usize) -> usize {
    n.max(1).to_string().len().max(3)
}

/// A writer can fire notify events every millisecond. Re-map the file and
/// extend the index at most this often, folding everything that piled up into
/// one pass instead of re-mapping and re-laying out once per event.
const GROWTH_INTERVAL: Duration = Duration::from_millis(50);

/// Height reserved under the density map for the level-count chips. They wrap,
/// so the row count depends on the panel width *and* the translation — the
/// widest case (a narrow panel, German labels) needs three rows of ~30 px.
const MAP_CHIPS_HEIGHT: f32 = 96.0;
/// Sidebar toggle glyph (a column with entries).
const SIDEBAR_ICON: &str = "▤";
/// Arrow-key step for horizontal scrolling, in characters.
const HSCROLL_STEP_CHARS: f32 = 8.0;

struct App {
    t0: Instant,
    /// Kept so the notify callback can wake the UI even when it is idle.
    ctx: egui::Context,
    bench_window: bool,
    scroll_bench: Option<ScrollBench>,
    scroll_offset: Option<f32>,
    first_frame_ms: Option<f64>,

    src: Option<Source>,
    /// Diff view, when two files were given (`logsight a.log b.log`).
    diff: Option<DiffState>,
    index: Arc<Mutex<LineIndex>>,
    indexer: Option<Indexer>,
    index_done: bool,
    index_progress: f32,
    index_ms: u64,
    counts: levels::Counts,
    total_lines: usize,

    rules: RuleSet,
    settings_path: PathBuf,
    row_cache: RowCache,
    font: egui::FontId,
    row_height: f32,
    num_width: usize,

    /// Width of one monospace cell, in points. Used to turn the longest line's
    /// byte count into an estimated content width for horizontal scrolling.
    char_w: f32,
    /// Longest line in the file, published by the indexer.
    max_line_len: usize,
    /// Current horizontal scroll offset (content x - viewport x), always kept
    /// inside `0..=content_w - viewport_w`.
    h_offset: f32,
    /// One-frame request to force the horizontal offset (file open, arrow keys,
    /// Home/End). The `ScrollArea` owns the offset otherwise, so wheel and
    /// scrollbar input is never overwritten.
    h_target: Option<f32>,
    /// Last frame's geometry, needed to clamp keyboard scrolling.
    content_w: f32,
    viewport_w: f32,

    /// Expanded row, and its full text (rebuilt only when the selection moves,
    /// so a 100 KiB line is decoded once, not every frame).
    detail: DetailState,
    detail_text: String,
    /// Parsed shape of the selected line, derived with `detail_text` so the JSON
    /// is not re-parsed every frame either.
    detail_json: detail::JsonView,

    /// Right sidebar: which tab, whether it is open, remembered width.
    sidebar: sidebar::State,
    /// `sidebar_open` as it was stored, used once the window width is known (a
    /// narrow window starts collapsed).
    sidebar_saved_open: Option<bool>,
    /// A drag moved the panel width and it has not been written to the config
    /// file yet.
    sidebar_width_dirty: bool,
    /// One-shot: scroll the log view to this line on the next frame.
    scroll_jump: Option<usize>,
    /// One-shot: select this line as soon as the index can resolve it (`--goto`).
    pending_select: Option<usize>,
    /// Top row of the log view as a file line, and how many rows fit: what the
    /// map's viewport marker points at.
    view_top_line: usize,
    view_rows: usize,

    /// Persisted language setting (`auto` / `en` / `zh-CN`).
    language: String,
    /// Manual encoding override; `None` = follow detection.
    enc_choice: Option<Encoding>,

    ui: Ui,
    matcher: Option<Matcher>,
    matcher_error: Option<String>,
    level_filter: [bool; COUNT],

    scan: Option<ScanJob>,
    result: Option<Arc<Vec<usize>>>,
    /// Index into `result` of the current F3 / Shift+F3 hit.
    match_pos: Option<usize>,
    scan_ms: Option<u64>,
    scan_progress: f32,
    result_stale: bool,
    dirty: bool,

    follow: bool,
    /// Where the tail is: pinned to the bottom, paused by a scroll, or
    /// counting the lines that arrived while paused.
    follow_state: FollowState,
    /// Last time a notify burst was folded into the index ([`GROWTH_INTERVAL`]).
    last_growth: Option<Instant>,
    watcher: Option<notify::RecommendedWatcher>,
    watch_flag: Arc<AtomicBool>,

    current_line: usize,
    /// Line an explicit jump asked for; kept as `current_line` while it stays
    /// visible instead of falling back to the topmost visible row.
    anchor_line: Option<usize>,
    rss_mb: Option<f64>,
    private_mb: Option<f64>,
    rss_at: Instant,
    notice: Option<String>,
    notice_err: bool,
    /// Drop feedback shown in the status bar ("one file at a time").
    drop_notice: Option<String>,
    /// Windows file association: `None` until the registry is read, then the
    /// state the switch shows. Never persisted — the registry is the truth.
    #[cfg_attr(not(windows), allow(dead_code))]
    assoc_on: Option<bool>,
}

impl App {
    fn new(
        cc: &eframe::CreationContext<'_>,
        t0: Instant,
        rules: RuleSet,
        bench_window: bool,
        language: String,
        settings_path: PathBuf,
    ) -> App {
        let font = egui::FontId::monospace(fonts::LOG_FONT_SIZE);
        // Derived from the face's metrics, so it follows the font size.
        let row_height = cc.egui_ctx.fonts_mut(|f| f.row_height(&font)).round() + 3.0;
        let char_w = cc.egui_ctx.fonts_mut(|f| f.glyph_width(&font, '0')).max(1.0);
        // The window size is not known yet; `INFINITY` means "wide", so the
        // sidebar opens unless it was explicitly closed, and the first frame
        // re-decides with the real width (a narrow window starts collapsed).
        let saved = config::load_sidebar(Some(&settings_path));
        let sidebar = sidebar::State::restore(
            saved.open,
            saved.tab.as_deref().and_then(Tab::parse),
            saved.width.unwrap_or(sidebar::WIDTH_DEFAULT),
            f32::INFINITY,
        );
        App {
            t0,
            ctx: cc.egui_ctx.clone(),
            bench_window,
            scroll_bench: None,
            scroll_offset: None,
            first_frame_ms: None,
            src: None,
            diff: None,
            index: Arc::new(Mutex::new(LineIndex::new())),
            indexer: None,
            index_done: false,
            index_progress: 0.0,
            index_ms: 0,
            counts: levels::Counts::default(),
            total_lines: 0,
            rules,
            settings_path,
            row_cache: RowCache::default(),
            font,
            row_height,
            num_width: 6,
            char_w,
            max_line_len: 0,
            h_offset: 0.0,
            h_target: None,
            content_w: 0.0,
            viewport_w: 0.0,
            detail: DetailState::new(),
            detail_text: String::new(),
            detail_json: detail::JsonView::Invalid,
            sidebar,
            sidebar_saved_open: saved.open,
            sidebar_width_dirty: false,
            scroll_jump: None,
            pending_select: None,
            view_top_line: 0,
            view_rows: 0,
            language,
            enc_choice: None,
            ui: Ui::default(),
            matcher: None,
            matcher_error: None,
            level_filter: [true; COUNT],
            scan: None,
            result: None,
            match_pos: None,
            scan_ms: None,
            scan_progress: 0.0,
            result_stale: false,
            dirty: false,
            follow: false,
            follow_state: FollowState::new(0),
            last_growth: None,
            watcher: None,
            watch_flag: Arc::new(AtomicBool::new(false)),
            current_line: 0,
            anchor_line: None,
            rss_mb: None,
            private_mb: None,
            rss_at: Instant::now(),
            notice: None,
            notice_err: false,
            drop_notice: None,
            assoc_on: None,
        }
    }

    fn start_scroll_bench(&mut self, rows_total: usize, rows_per_frame: usize) {
        self.scroll_bench = Some(ScrollBench {
            rows_total,
            rows_per_frame,
            frame: 0,
            warmup: 20,
            dts: Vec::new(),
            t0: Instant::now(),
        });
    }

    /// Drive a synthetic scroll and collect per-frame deltas. This exercises
    /// exactly the interactive path: scroll offset -> new visible range ->
    /// decode + highlight + layout of the newly revealed rows.
    fn step_scroll_bench(&mut self, ctx: &egui::Context) {
        let Some(b) = &mut self.scroll_bench else { return };
        b.frame += 1;
        if b.frame > b.warmup {
            b.dts.push(ctx.input(|i| i.unstable_dt));
        }
        let scrolled = b.frame.saturating_sub(b.warmup) * b.rows_per_frame;
        self.scroll_offset = Some(scrolled as f32 * self.row_height);
        if scrolled >= b.rows_total {
            let mut dts = std::mem::take(&mut b.dts);
            dts.sort_by(|a, z| a.partial_cmp(z).unwrap());
            let pick = |q: f32| dts[((dts.len() as f32 - 1.0) * q) as usize] * 1000.0;
            let total_ms = b.t0.elapsed().as_secs_f64() * 1000.0;
            println!(
                "SCROLL_BENCH rows={} frames={} total_ms={:.0} p50_ms={:.2} p95_ms={:.2} max_ms={:.2} rows_per_s={:.0}",
                b.rows_total,
                dts.len(),
                total_ms,
                pick(0.5),
                pick(0.95),
                pick(1.0),
                b.rows_total as f64 / (total_ms / 1000.0)
            );
            use std::io::Write;
            let _ = std::io::stdout().flush();
            self.scroll_bench = None;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ctx.request_repaint();
    }

    fn install_dark_theme(&self, ctx: &egui::Context) {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = egui::Color32::from_rgb(0x22, 0x27, 0x2e);
        visuals.window_fill = palette::BG;
        visuals.extreme_bg_color = palette::BG;
        visuals.override_text_color = Some(palette::TEXT);
        ctx.set_theme(egui::ThemePreference::Dark);
        ctx.set_visuals_of(egui::Theme::Dark, visuals);
        ctx.style_mut_of(egui::Theme::Dark, |s| {
            s.spacing.item_spacing = egui::vec2(6.0, 4.0);
            // Solid bars instead of egui's floating ones: a log view has to show
            // where it is — horizontally too — without waiting for a hover.
            s.spacing.scroll = egui::style::ScrollStyle::solid();
        });
    }

    // ------------------------------------------------------------ file open

    /// Drop the single-file view state (indexer, search, selection, scroll).
    /// The caller decides what replaces it: [`App::open`] or [`App::open_diff`].
    fn reset_single(&mut self) {
        // Dropping the indexer joins its thread before the mapping goes away.
        self.indexer = None;
        self.scan = None;
        self.result = None;
        self.matcher = None;
        self.dirty = true;
        self.current_line = 0;
        self.match_pos = None;
        self.anchor_line = None;
        self.close_goto();
        self.index = Arc::new(Mutex::new(LineIndex::new()));
        self.index_done = false;
        self.index_progress = 0.0;
        self.index_ms = 0;
        self.counts = levels::Counts::default();
        self.total_lines = 0;
        self.row_cache.clear();
        self.enc_choice = None; // a new file starts in auto mode
        self.follow_state = FollowState::new(0);
        self.last_growth = None;
        self.max_line_len = 0;
        self.reset_hscroll();
        self.clear_detail();
        self.pending_select = None;
        self.scroll_jump = None;
        self.view_top_line = 0;
        self.view_rows = 0;
    }

    fn open(&mut self, path: PathBuf) {
        self.diff = None;
        self.drop_notice = None;
        self.reset_single();
        self.src = None;

        match Source::open(&path) {
            Ok(src) => {
                self.num_width = 6;
                let name = src
                    .path
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default();
                let size = fmt_mb(src.len);
                let enc = src.enc.name();
                self.indexer = Some(Indexer::spawn(
                    self.index.clone(),
                    src.data.clone(),
                    src.len,
                    src.enc,
                ));
                self.notice = Some(i18n::tr_args(
                    "notice.opened",
                    &[("name", &name), ("size", &size), ("encoding", enc)],
                ));
                self.notice_err = false;
                self.src = Some(src);
                if self.follow {
                    self.start_watcher();
                }
            }
            Err(e) => {
                self.src = None;
                let path = path.display().to_string();
                let error = e.to_string();
                self.notice = Some(i18n::tr_args(
                    "notice.open_failed",
                    &[("path", &path), ("error", &error)],
                ));
                self.notice_err = true;
            }
        }
    }

    /// Open the side-by-side diff view for two files: mmap both, run the
    /// comparison on a worker thread, and show "comparing…" until it lands.
    /// Replaces the single-file view (its indexer is dropped first).
    fn open_diff(&mut self, a_path: PathBuf, b_path: PathBuf) {
        self.diff = None;
        self.drop_notice = None;
        self.reset_single();
        self.src = None;
        self.follow = false;
        self.watcher = None;
        let open_failed = |path: &std::path::Path, e: &std::io::Error| {
            i18n::tr_args(
                "notice.open_failed",
                &[
                    ("path", &path.display().to_string()),
                    ("error", &e.to_string()),
                ],
            )
        };
        let a = match Source::open(&a_path) {
            Ok(s) => s,
            Err(e) => {
                self.notice = Some(open_failed(&a_path, &e));
                self.notice_err = true;
                return;
            }
        };
        let b = match Source::open(&b_path) {
            Ok(s) => s,
            Err(e) => {
                // The first file is fine: show it alone and say what failed.
                let failed = open_failed(&b_path, &e);
                self.open(a_path);
                self.notice = Some(failed);
                self.notice_err = true;
                return;
            }
        };
        let a_name = file_label(&a.path);
        let b_name = file_label(&b.path);
        let slot: Arc<Mutex<Option<(DiffDoc, u64)>>> = Arc::new(Mutex::new(None));
        let out = slot.clone();
        let (a_data, a_enc, b_data, b_enc) = (a.data.clone(), a.enc, b.data.clone(), b.enc);
        thread::spawn(move || {
            let t = Instant::now();
            let doc = diff::diff_files(&a_data, a_enc, &b_data, b_enc);
            let ms = t.elapsed().as_millis() as u64;
            if let Ok(mut g) = out.lock() {
                *g = Some((doc, ms));
            }
        });
        self.diff = Some(DiffState {
            a,
            b,
            a_name,
            b_name,
            slot,
            doc: None,
            segs: Vec::new(),
            change_rows: Vec::new(),
            total_rows: 0,
            pos: None,
            scroll_jump: None,
            last_offset_y: 0.0,
            jumped: false,
            num_width_a: 3,
            num_width_b: 3,
            ms: None,
            cache_a: RowCache::default(),
            cache_b: RowCache::default(),
        });
        self.notice = None;
        self.notice_err = false;
        self.ctx.request_repaint();
    }

    /// Take the comparison once the worker thread has produced it.
    fn poll_diff(&mut self, ctx: &egui::Context) {
        let Some(d) = self.diff.as_mut() else {
            return;
        };
        if d.doc.is_some() {
            return;
        }
        let got = d.slot.lock().ok().and_then(|mut g| g.take());
        let Some((doc, ms)) = got else {
            ctx.request_repaint_after(Duration::from_millis(30));
            return;
        };
        d.num_width_a = digits(doc.a_starts.len());
        d.num_width_b = digits(doc.b_starts.len());
        let (segs, total) = diff::side_by_side_rows(&doc.diff.hunks);
        d.change_rows = diff::change_rows(&doc.diff.hunks, &segs);
        d.segs = segs;
        d.total_rows = total;
        d.ms = Some(ms);
        d.doc = Some(doc);
        ctx.request_repaint();
    }

    /// F7 / Shift+F7 (and the bar buttons): jump to the next / previous
    /// difference, wrapping around, and scroll it near the top of the view.
    fn step_diff(&mut self, forward: bool) {
        if self.diff.as_ref().is_none_or(|d| d.doc.is_none()) {
            return;
        }
        let mut moved = false;
        if let Some(d) = self.diff.as_mut() {
            let next = if forward {
                nav::next_match(d.pos, d.change_rows.len())
            } else {
                nav::prev_match(d.pos, d.change_rows.len())
            };
            if let Some(i) = next {
                d.pos = Some(i);
                d.scroll_jump = Some(d.change_rows[i]);
                moved = true;
            }
        }
        if !moved {
            self.notice = Some(i18n::tr("diff.identical"));
            self.notice_err = false;
        }
    }

    /// What the diff top bar and status bar show, snapshotted out of `self`.
    fn diff_bar(&self) -> Option<DiffBar> {
        let d = self.diff.as_ref()?;
        Some(DiffBar {
            a_name: d.a_name.clone(),
            b_name: d.b_name.clone(),
            a_tip: d.a.path.display().to_string(),
            b_tip: d.b.path.display().to_string(),
            a_size: fmt_mb(d.a.len),
            b_size: fmt_mb(d.b.len),
            stats: d.doc.as_ref().map(|doc| doc.diff.stats),
            degraded: d.doc.as_ref().is_some_and(|doc| doc.diff.degraded),
            ms: d.ms,
            changes: d.change_rows.len(),
            pos: d.pos,
        })
    }

    /// Switch the UI language, persist the setting, and drop cached row
    /// galleys (the truncation note is translated and lives in them).
    fn set_language(&mut self, setting: String) {
        i18n::set_language(&setting);
        let display = i18n::language_name(&setting);
        self.language = setting.clone();
        self.row_cache.clear();
        if let Some(d) = &mut self.diff {
            d.cache_a.clear();
            d.cache_b.clear();
        }
        let save_error = config::save_language(&self.settings_path, &setting)
            .err()
            .map(|e| e.to_string());
        self.notice = Some(match &save_error {
            Some(e) => i18n::tr_args("notice.settings_failed", &[("error", e)]),
            None => i18n::tr_args("notice.language", &[("language", &display)]),
        });
        self.notice_err = save_error.is_some();
    }

    /// `None` = auto. Re-decoding is free (the index is byte offsets); only a
    /// change of newline width (UTF-16 vs everything else) invalidates the
    /// index, so only then is it rebuilt.
    fn set_encoding(&mut self, choice: Option<Encoding>) {
        self.enc_choice = choice;
        let (target, old_width) = match &self.src {
            Some(src) => (choice.unwrap_or(src.detected), src.enc.nl_width()),
            None => return,
        };
        let Some(src) = &mut self.src else { return };
        if src.enc == target {
            return;
        }
        src.enc = target;
        self.row_cache.clear();
        self.dirty = true;
        if target.nl_width() != old_width {
            let (data, len) = (src.data.clone(), src.len);
            self.indexer = None;
            self.index = Arc::new(Mutex::new(LineIndex::new()));
            self.total_lines = 0;
            self.index_done = false;
            self.index_progress = 0.0;
            self.index_ms = 0;
            self.counts = levels::Counts::default();
            self.follow_state = FollowState::new(0);
            self.indexer = Some(Indexer::spawn(self.index.clone(), data, len, target));
        }
        let mode = self.encoding_mode();
        self.notice = Some(i18n::tr_args(
            "notice.encoding",
            &[("encoding", target.name()), ("mode", &mode)],
        ));
        self.notice_err = false;
    }

    fn encoding_mode(&self) -> String {
        if self.enc_choice.is_some() {
            i18n::tr("status.enc_manual")
        } else {
            i18n::tr("status.enc_auto")
        }
    }

    fn reload_rules(&mut self) {
        self.rules = RuleSet::load(config::find_existing().as_deref());
        self.row_cache.clear();
        if let Some(d) = &mut self.diff {
            d.cache_a.clear();
            d.cache_b.clear();
        }
        if let Some(e) = &self.rules.error {
            self.notice = Some(i18n::tr_args("notice.rules_error", &[("error", e)]));
            self.notice_err = true;
        } else {
            self.notice = Some(match &self.rules.loaded_from {
                Some(p) => i18n::tr_args(
                    "notice.rules_reloaded",
                    &[("path", &p.display().to_string())],
                ),
                None => i18n::tr("notice.rules_builtin"),
            });
            self.notice_err = false;
        }
    }

    fn set_follow(&mut self, on: bool) {
        if on && self.diff.is_some() {
            // The diff compares two static snapshots; there is no tail to follow.
            self.notice = Some(i18n::tr("notice.diff_no_follow"));
            self.notice_err = false;
            return;
        }
        self.follow = on;
        if on {
            // Turning follow on always means "show me the tail": whatever was
            // scrolled away from is not interesting anymore.
            self.follow_state.request_resume();
            self.start_watcher();
        } else {
            self.watcher = None;
        }
    }

    fn start_watcher(&mut self) {
        let Some(src) = &self.src else { return };
        let flag = self.watch_flag.clone();
        let ctx = self.ctx.clone();
        let mut w = match notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            if let Ok(ev) = res {
                if matches!(
                    ev.kind,
                    notify::EventKind::Modify(_) | notify::EventKind::Create(_)
                ) {
                    flag.store(true, Ordering::SeqCst);
                    // Without this the window only updates on mouse movement.
                    ctx.request_repaint();
                }
            }
        }) {
            Ok(w) => w,
            Err(e) => {
                self.notice = Some(i18n::tr_args(
                    "notice.follow_unavailable",
                    &[("error", &e.to_string())],
                ));
                self.notice_err = true;
                return;
            }
        };
        use notify::Watcher;
        if let Err(e) = w.watch(&src.path, notify::RecursiveMode::NonRecursive) {
            self.notice = Some(i18n::tr_args(
                "notice.follow_unavailable",
                &[("error", &e.to_string())],
            ));
            self.notice_err = true;
            return;
        }
        self.watcher = Some(w);
    }

    fn refresh_if_grown(&mut self, ctx: &egui::Context) {
        if !self.watch_flag.load(Ordering::SeqCst) {
            return;
        }
        if let Some(last) = self.last_growth {
            let waited = last.elapsed();
            if waited < GROWTH_INTERVAL {
                // Leave the flag set and come back when the window opens; every
                // byte written in between is picked up by that one pass.
                ctx.request_repaint_after(GROWTH_INTERVAL - waited);
                return;
            }
        }
        self.last_growth = Some(Instant::now());
        self.watch_flag.store(false, Ordering::SeqCst);
        let Some(src) = &mut self.src else { return };
        match src.refresh() {
            Ok(Refresh::Grew) => {
                if let Some(ix) = &self.indexer {
                    ix.set_data(src.data.clone(), src.len);
                }
                self.result_stale = true;
                self.index_done = false;
                self.row_cache.clear();
            }
            Ok(Refresh::Reset) => {
                // Truncated or rotated: the old byte offsets, and every search
                // hit found in the old file, belong to content that is gone.
                if let Some(ix) = &self.indexer {
                    ix.reset(src.data.clone(), src.len);
                }
                self.total_lines = 0;
                self.current_line = 0;
                self.match_pos = None;
                self.anchor_line = None;
                self.max_line_len = 0;
                self.reset_hscroll();
                self.clear_detail();
                self.follow_state.on_truncate();
                self.result_stale = true;
                self.index_done = false;
                self.row_cache.clear();
                self.dirty = true;
            }
            Ok(Refresh::Unchanged) => {}
            Err(e) => {
                self.notice = Some(i18n::tr_args(
                    "notice.refresh_failed",
                    &[("error", &e.to_string())],
                ));
                self.notice_err = true;
            }
        }
    }

    // --------------------------------------------------------------- status

    fn poll_index(&mut self) {
        let g = self.index.lock().unwrap();
        self.total_lines = g.total_lines;
        self.index_done = g.done;
        self.counts = g.counts;
        self.index_ms = g.elapsed_ms;
        self.max_line_len = g.max_line_len;
        self.index_progress = match &self.src {
            Some(s) => g.progress(s.len),
            None => 1.0,
        };
        let digits = self.total_lines.to_string().len().max(6);
        drop(g);
        if digits != self.num_width {
            // the gutter is painted separately, so no cached galley depends on
            // its width; only the horizontal scroll range moves
            self.num_width = digits;
        }
    }

    fn query(&self) -> Query {
        Query::new(self.ui.search.clone(), self.ui.regex, self.ui.case_sensitive)
    }

    fn level_filtered(&self) -> bool {
        self.level_filter.iter().any(|b| !b)
    }

    /// Which rows are visible: `None` = every line.
    fn subset(&self) -> Option<Arc<Vec<usize>>> {
        let collapse = (self.ui.only_matching && !self.query().is_empty()) || self.level_filtered();
        if collapse {
            self.result.clone().or_else(|| Some(Arc::new(Vec::new())))
        } else {
            None
        }
    }

    fn start_scan(&mut self) {
        if let Some(j) = &self.scan {
            j.ctl.cancel();
        }
        self.scan = None;
        self.result = None;
        self.match_pos = None;
        self.anchor_line = None;
        self.result_stale = false;
        self.scan_ms = None;
        self.scan_progress = 0.0;

        let q = self.query();
        let matcher = if q.is_empty() {
            None
        } else {
            match Matcher::new(&q) {
                Ok(m) => Some(m),
                Err(e) => {
                    self.matcher_error = Some(e.clone());
                    self.notice = Some(i18n::tr_args("notice.search_error", &[("error", &e)]));
                    self.notice_err = true;
                    None
                }
            }
        };
        self.matcher = matcher.clone();
        if matcher.is_some() {
            self.matcher_error = None;
        }
        let levels_needed = self.level_filtered();
        if matcher.is_none() && !levels_needed {
            self.row_cache.clear();
            return;
        }
        let Some(src) = &self.src else { return };
        let data = src.data.clone();
        let enc = src.enc;
        let ctl = ScanCtl::new(data.len() as u64);
        let level_filter = self.level_filter;
        let out = Arc::new(Mutex::new(None));
        let ms = Arc::new(AtomicU64::new(0));
        let out2 = out.clone();
        let ms2 = ms.clone();
        let ctl2 = ctl.clone();
        let handle = thread::Builder::new()
            .name("logsight-scan".into())
            .spawn(move || {
                let t = Instant::now();
                let res = logsight::search::scan_lines(&data, enc, &ctl2, &mut |_, line| {
                    if let Some(m) = &matcher {
                        if !m.is_match(line) {
                            return false;
                        }
                    }
                    if levels_needed && !level_filter[levels::classify(line).idx()] {
                        return false;
                    }
                    true
                });
                ms2.store(t.elapsed().as_millis() as u64, Ordering::Relaxed);
                *out2.lock().unwrap() = Some(res);
            })
            .ok();
        if let Some(h) = handle {
            self.scan = Some(ScanJob {
                ctl,
                out,
                ms,
                _handle: h,
            });
        }
    }

    fn poll_scan(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.scan else { return };
        self.scan_progress = job.ctl.fraction();
        let done = job.out.lock().unwrap().is_some();
        if !done {
            ctx.request_repaint_after(Duration::from_millis(70));
            return;
        }
        let taken = job.out.lock().unwrap().take().unwrap_or(None);
        let ms = job.ms.load(Ordering::Relaxed);
        self.scan = None;
        self.match_pos = None;
        self.scan_ms = Some(ms);
        match taken {
            Some(lines) => {
                self.result = Some(Arc::new(lines));
                self.row_cache.clear();
            }
            None => {
                // cancelled: keep showing everything
                self.result = None;
            }
        }
    }

    // ------------------------------------------------------------------ UI

    /// The language label + dropdown, shared by the single-file and diff bars.
    fn language_combo(&mut self, ui: &mut egui::Ui) {
        ui.label(
            egui::RichText::new(i18n::tr("ui.language"))
                .color(palette::GUTTER)
                .small(),
        );
        let mut language = self.language.clone();
        egui::ComboBox::from_id_salt("language")
            .width(80.0)
            .selected_text(i18n::language_name(&self.language))
            .show_ui(ui, |ui| {
                for code in i18n::CHOICES {
                    ui.selectable_value(&mut language, code.to_string(), i18n::language_name(code));
                }
            });
        if language != self.language {
            self.set_language(language);
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("top").show(ui, |ui| {
            // Wrapping, not clipping: a verbose translation must push controls to
            // a second line rather than hide the language/encoding dropdowns.
            ui.horizontal_wrapped(|ui| {
                if ui.button(i18n::tr("ui.open")).clicked() {
                    if let Some(p) = rfd::FileDialog::new()
                        .add_filter(
                            i18n::tr("ui.open.log_files"),
                            &["log", "txt", "jsonl", "out", "err", "trace"],
                        )
                        .add_filter(i18n::tr("ui.open.all_files"), &["*"])
                        .pick_file()
                    {
                        self.open(p);
                    }
                }
                ui.separator();
                match &self.src {
                    Some(s) => {
                        let name = s
                            .path
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| s.path.display().to_string());
                        ui.label(egui::RichText::new(name).strong());
                        ui.label(
                            egui::RichText::new(fmt_mb(s.len))
                                .color(palette::GUTTER)
                                .small(),
                        );
                    }
                    None => {
                        ui.label(
                            egui::RichText::new(i18n::tr("ui.no_file"))
                                .color(palette::GUTTER),
                        );
                    }
                }
                ui.separator();
                let prev = (self.ui.search.clone(), self.ui.case_sensitive, self.ui.regex);
                let resp = ui.add_sized(
                    [280.0, 22.0],
                    egui::TextEdit::singleline(&mut self.ui.search)
                        .hint_text(i18n::tr("ui.search_hint")),
                );
                if self.ui.focus_search {
                    resp.request_focus();
                    self.ui.focus_search = false;
                }
                if ui
                    .selectable_label(self.ui.case_sensitive, "Aa")
                    .on_hover_text(i18n::tr("ui.case_tip"))
                    .clicked()
                {
                    self.ui.case_sensitive = !self.ui.case_sensitive;
                }
                if ui
                    .selectable_label(self.ui.regex, ".*")
                    .on_hover_text(i18n::tr("ui.regex_tip"))
                    .clicked()
                {
                    self.ui.regex = !self.ui.regex;
                }
                if ui
                    .selectable_label(self.ui.only_matching, i18n::tr("ui.only_matches"))
                    .on_hover_text(i18n::tr("ui.only_matches_tip"))
                    .clicked()
                {
                    self.ui.only_matching = !self.ui.only_matching;
                }
                let prev_follow = self.follow;
                if ui
                    .selectable_label(self.follow, i18n::tr("ui.follow"))
                    .on_hover_text(i18n::tr("ui.follow_tip"))
                    .clicked()
                {
                    self.set_follow(!prev_follow);
                }
                if ui.button(i18n::tr("ui.reload_rules")).clicked() {
                    self.reload_rules();
                }
                if ui
                    .selectable_label(self.sidebar.open, SIDEBAR_ICON)
                    .on_hover_text(i18n::tr("ui.sidebar_tip"))
                    .clicked()
                {
                    self.toggle_sidebar();
                }
                let now = (self.ui.search.clone(), self.ui.case_sensitive, self.ui.regex);
                if now != prev {
                    self.dirty = true;
                }
                if resp.changed() {
                    self.dirty = true;
                }
                ui.separator();
                self.language_combo(ui);

                ui.label(
                    egui::RichText::new(i18n::tr("ui.encoding"))
                        .color(palette::GUTTER)
                        .small(),
                );
                let mut enc: Option<Encoding> = self.enc_choice;
                let enc_text = match enc {
                    Some(e) => e.name().to_string(),
                    None => i18n::tr("ui.encoding.auto"),
                };
                egui::ComboBox::from_id_salt("encoding")
                    .width(96.0)
                    .selected_text(enc_text)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut enc, None, i18n::tr("ui.encoding.auto"));
                        for e in Encoding::CHOICES {
                            ui.selectable_value(&mut enc, Some(e), e.name());
                        }
                    });
                if enc != self.enc_choice {
                    self.set_encoding(enc);
                }
                #[cfg(windows)]
                {
                    ui.separator();
                    self.assoc_toggle(ui);
                }
            });
        });
    }

    /// Windows only: one click writes (or removes) the current-user `.log`
    /// association. The label follows the registry rather than a saved
    /// setting, so a manually removed ProgID shows up as "off" too.
    #[cfg(windows)]
    fn assoc_toggle(&mut self, ui: &mut egui::Ui) {
        let installed = *self.assoc_on.get_or_insert_with(assoc::installed);
        let resp = ui
            .selectable_label(installed, i18n::tr("ui.assoc"))
            .on_hover_text(i18n::tr("ui.assoc_tip"));
        if !resp.clicked() {
            return;
        }
        let outcome = if installed {
            assoc::uninstall().map(|left| {
                if left.is_empty() {
                    (i18n::tr("notice.assoc_off"), false)
                } else {
                    (
                        i18n::tr_args("notice.assoc_left", &[("detail", &left.join(", "))]),
                        true,
                    )
                }
            })
        } else {
            match std::env::current_exe() {
                Ok(exe) => assoc::install(&exe).map(|()| (i18n::tr("notice.assoc_on"), false)),
                Err(e) => Err(format!("cannot locate this exe: {e}")),
            }
        };
        match outcome {
            Ok((message, err)) => {
                self.notice = Some(message);
                self.notice_err = err;
            }
            Err(e) => {
                self.notice = Some(i18n::tr_args("notice.assoc_failed", &[("error", &e)]));
                self.notice_err = true;
            }
        }
        // Re-read instead of assuming: a partly applied change must not leave
        // the switch claiming a state the registry does not have.
        self.assoc_on = Some(assoc::installed());
    }

    fn filter_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("filters").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(i18n::tr("ui.levels")).color(palette::GUTTER));
                let all_on = self.level_filter.iter().all(|b| *b);
                if ui
                    .selectable_label(all_on, i18n::tr("ui.levels.all"))
                    .on_hover_text(i18n::tr("ui.levels.all_tip"))
                    .clicked()
                {
                    self.level_filter = [true; COUNT];
                    self.dirty = true;
                }
                for l in levels::ALL {
                    let i = l.idx();
                    let n = self.counts.get(l);
                    let text = egui::RichText::new(format!("{} {n}", l.label()))
                        .color(if self.level_filter[i] {
                            palette::level(l)
                        } else {
                            palette::GUTTER
                        });
                    if ui
                        .selectable_label(self.level_filter[i], text)
                        .clicked()
                    {
                        self.level_filter[i] = !self.level_filter[i];
                        self.dirty = true;
                    }
                }
                ui.separator();
                if let Some(e) = &self.rules.error {
                    ui.label(
                        egui::RichText::new(i18n::tr_args("ui.rules_error", &[("error", e)]))
                            .color(egui::Color32::from_rgb(0xff, 0xa5, 0x6b)),
                    );
                }
                if let Some(n) = &self.notice {
                    let color = if self.notice_err {
                        egui::Color32::from_rgb(0xff, 0x8a, 0x8a)
                    } else {
                        palette::GUTTER
                    };
                    ui.label(egui::RichText::new(n).color(color).small());
                }
                if self.result_stale {
                    ui.label(
                        egui::RichText::new(i18n::tr("ui.stale"))
                            .color(egui::Color32::from_rgb(0xff, 0xd1, 0x66))
                            .small(),
                    );
                }
            });
        });
    }

    /// Right end of a status bar: a live drop hint, otherwise the shortcut
    /// cheat sheet. The hint replaces the cheat sheet rather than pushing the
    /// status items off the bar.
    fn status_hint(&self, ui: &mut egui::Ui, default_key: &str) {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            match &self.drop_notice {
                Some(text) => ui.label(
                    egui::RichText::new(text)
                        .color(egui::Color32::from_rgb(0xff, 0xd1, 0x66))
                        .small(),
                ),
                None => ui.label(
                    egui::RichText::new(i18n::tr(default_key))
                        .color(palette::GUTTER)
                        .small(),
                ),
            };
        });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                let mode = self.encoding_mode();
                let shown = self.subset().map(|s| s.len());
                let total = self.total_lines;
                let mut pos = i18n::tr_args(
                    "status.line",
                    &[
                        ("line", &(self.current_line + 1).to_string()),
                        ("total", &total.to_string()),
                    ],
                );
                if let Some(n) = shown {
                    pos.push(' ');
                    pos.push_str(&i18n::tr_args("status.shown", &[("count", &n.to_string())]));
                }
                let line_resp = ui
                    .add(egui::Label::new(pos).sense(egui::Sense::click()))
                    .on_hover_text(i18n::tr("status.line_tip"));
                if line_resp.clicked() {
                    self.open_goto();
                }
                ui.separator();
                if let Some(s) = &self.src {
                    ui.label(
                        egui::RichText::new(i18n::tr_args(
                            "status.encoding",
                            &[("encoding", s.enc.name()), ("mode", &mode)],
                        ))
                        .color(palette::GUTTER),
                    );
                }
                ui.separator();
                if self.index_done {
                    ui.label(
                        egui::RichText::new(i18n::tr_args(
                            "status.indexed",
                            &[("ms", &self.index_ms.to_string())],
                        ))
                        .color(palette::GUTTER),
                    );
                } else {
                    ui.label(
                        egui::RichText::new(i18n::tr_args(
                            "status.indexing",
                            &[
                                ("percent", &format!("{:.0}", self.index_progress * 100.0)),
                                ("lines", &self.total_lines.to_string()),
                                ("ms", &self.index_ms.to_string()),
                            ],
                        ))
                        .color(palette::GUTTER),
                    );
                }
                ui.separator();
                if self.scan.is_some() {
                    ui.label(
                        egui::RichText::new(i18n::tr_args(
                            "status.scanning",
                            &[("percent", &format!("{:.0}", self.scan_progress * 100.0))],
                        ))
                        .color(egui::Color32::from_rgb(0xff, 0xd1, 0x66)),
                    );
                } else if let Some(r) = &self.result {
                    let ms = self.scan_ms.unwrap_or(0);
                    ui.label(i18n::tr_args(
                        "status.matches",
                        &[("count", &r.len().to_string()), ("ms", &ms.to_string())],
                    ));
                    if let Some(pos) = self.match_pos.filter(|&p| p < r.len()) {
                        ui.label(i18n::tr_args(
                            "status.match_pos",
                            &[
                                ("index", &(pos + 1).to_string()),
                                ("count", &r.len().to_string()),
                            ],
                        ));
                    }
                }
                ui.separator();
                let na = "n/a".to_string();
                let rss = self
                    .rss_mb
                    .map(|m| format!("{m:.0} MB"))
                    .unwrap_or_else(|| na.clone());
                let private = self
                    .private_mb
                    .map(|m| format!("{m:.0} MB"))
                    .unwrap_or(na);
                ui.label(
                    egui::RichText::new(i18n::tr_args(
                        "status.mem",
                        &[("rss", &rss), ("private", &private)],
                    ))
                    .color(palette::GUTTER),
                )
                .on_hover_text(i18n::tr("status.mem_tip"));
                self.status_hint(ui, "status.shortcuts");
            });
        });
    }

    // ------------------------------------------------------------ diff view

    /// Top bar of the diff view: leave-diff, both file names, the
    /// `+N / -M / =K` summary, previous/next difference and the language
    /// dropdown. `--follow` / open errors show up as a notice here too.
    fn diff_top_bar(&mut self, ui: &mut egui::Ui) {
        let Some(bar) = self.diff_bar() else {
            return;
        };
        let mut exit = false;
        let mut step: Option<bool> = None;
        egui::Panel::top("diff_top").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button(i18n::tr("diff.exit"))
                    .on_hover_text(i18n::tr("diff.exit_tip"))
                    .clicked()
                {
                    exit = true;
                }
                ui.separator();
                ui.label(egui::RichText::new(&bar.a_name).strong())
                    .on_hover_text(&bar.a_tip);
                ui.label(
                    egui::RichText::new(&bar.a_size)
                        .color(palette::GUTTER)
                        .small(),
                );
                ui.label(egui::RichText::new("↔").color(palette::GUTTER));
                ui.label(egui::RichText::new(&bar.b_name).strong())
                    .on_hover_text(&bar.b_tip);
                ui.label(
                    egui::RichText::new(&bar.b_size)
                        .color(palette::GUTTER)
                        .small(),
                );
                ui.separator();
                match bar.stats {
                    None => {
                        ui.label(
                            egui::RichText::new(i18n::tr("diff.computing")).color(palette::GUTTER),
                        );
                    }
                    Some(s) => {
                        let added = s.added.to_string();
                        let removed = s.removed.to_string();
                        let equal = s.equal.to_string();
                        ui.label(
                            egui::RichText::new(i18n::tr_args("diff.added", &[("count", &added)]))
                                .color(palette::DIFF_ADD_BAR),
                        )
                        .on_hover_text(i18n::tr("diff.stats_tip"));
                        ui.label(egui::RichText::new("/").color(palette::GUTTER));
                        ui.label(
                            egui::RichText::new(i18n::tr_args(
                                "diff.removed",
                                &[("count", &removed)],
                            ))
                            .color(palette::DIFF_DEL_BAR),
                        );
                        ui.label(egui::RichText::new("/").color(palette::GUTTER));
                        ui.label(
                            egui::RichText::new(i18n::tr_args("diff.equal", &[("count", &equal)]))
                                .color(palette::GUTTER),
                        );
                        ui.separator();
                        if ui
                            .button("◀")
                            .on_hover_text(i18n::tr("diff.prev_tip"))
                            .clicked()
                        {
                            step = Some(false);
                        }
                        if ui
                            .button("▶")
                            .on_hover_text(i18n::tr("diff.next_tip"))
                            .clicked()
                        {
                            step = Some(true);
                        }
                    }
                }
                if let Some(n) = &self.notice {
                    let color = if self.notice_err {
                        egui::Color32::from_rgb(0xff, 0x8a, 0x8a)
                    } else {
                        palette::GUTTER
                    };
                    ui.label(egui::RichText::new(n).color(color).small());
                }
                ui.separator();
                self.language_combo(ui);
            });
        });
        if exit {
            let path = self.diff.as_ref().map(|d| d.a.path.clone());
            if let Some(path) = path {
                self.open(path);
            }
        } else if let Some(forward) = step {
            self.step_diff(forward);
        }
    }

    /// Bottom bar of the diff view: which difference the view is at (k / K),
    /// the comparison time and the F7 / Shift+F7 hint.
    fn diff_status_bar(&mut self, ui: &mut egui::Ui) {
        let Some(bar) = self.diff_bar() else {
            return;
        };
        let degraded_color = egui::Color32::from_rgb(0xff, 0xd1, 0x66);
        egui::Panel::bottom("diff_status").show(ui, |ui| {
            ui.horizontal(|ui| {
                match bar.stats {
                    None => {
                        ui.label(
                            egui::RichText::new(i18n::tr("diff.computing")).color(palette::GUTTER),
                        );
                    }
                    Some(_) if bar.changes == 0 => {
                        ui.label(
                            egui::RichText::new(i18n::tr("diff.identical")).color(palette::GUTTER),
                        );
                    }
                    Some(_) => {
                        let index = bar.pos.map(|p| p + 1).unwrap_or(0).to_string();
                        let count = bar.changes.to_string();
                        ui.label(i18n::tr_args(
                            "diff.pos",
                            &[("index", &index), ("count", &count)],
                        ));
                        if bar.degraded {
                            ui.separator();
                            ui.label(
                                egui::RichText::new(i18n::tr("diff.degraded"))
                                    .color(degraded_color),
                            );
                        }
                    }
                }
                if let Some(ms) = bar.ms {
                    ui.separator();
                    let ms = ms.to_string();
                    ui.label(
                        egui::RichText::new(i18n::tr_args("diff.computed", &[("ms", &ms)]))
                            .color(palette::GUTTER),
                    );
                }
                self.status_hint(ui, "diff.shortcuts");
            });
        });
    }

    /// Diff view body: side-by-side virtual rows, only the visible ones laid
    /// out; left pane is file a, right pane file b.
    fn diff_body(&mut self, ui: &mut egui::Ui) {
        let Self {
            diff,
            rules,
            font,
            row_height,
            char_w,
            ..
        } = self;
        let row_h = *row_height;
        let cw = *char_w;
        egui::CentralPanel::default()
            .frame(egui::Frame {
                fill: palette::BG,
                ..Default::default()
            })
            .show(ui, |ui| {
                let Some(d) = diff.as_mut() else {
                    return;
                };
                let Some(doc) = d.doc.as_ref() else {
                    ui.centered_and_justified(|ui| {
                        ui.label(
                            egui::RichText::new(i18n::tr("diff.computing"))
                                .color(palette::GUTTER)
                                .size(17.0),
                        );
                    });
                    return;
                };
                if d.total_rows == 0 {
                    ui.centered_and_justified(|ui| {
                        ui.label(
                            egui::RichText::new(i18n::tr("diff.identical"))
                                .color(palette::GUTTER)
                                .size(17.0),
                        );
                    });
                    return;
                }
                let hunks = &doc.diff.hunks;
                let a_data: &[u8] = &d.a.data;
                let b_data: &[u8] = &d.b.data;
                let segs = &d.segs;
                let num_a = d.num_width_a;
                let num_b = d.num_width_b;
                let total = d.total_rows;
                let cache_a = &mut d.cache_a;
                let cache_b = &mut d.cache_b;
                let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);
                let jump = d.scroll_jump.take();
                d.jumped = jump.is_some();
                if let Some(row) = jump {
                    // the difference lands on the top row, so "diff k / K" stays
                    // correct even after the user scrolls a little from there
                    area = area.vertical_scroll_offset(row as f32 * row_h);
                }
                ui.spacing_mut().item_spacing.y = 0.0;
                let out = area.show_rows(ui, row_h, total, |ui, range| {
                    for row in range {
                        let (rect, _) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), row_h),
                            egui::Sense::hover(),
                        );
                        if !ui.is_rect_visible(rect) {
                            continue;
                        }
                        if let Some(info) = diff::row_at(hunks, segs, row) {
                            draw_diff_row(
                                ui, rect, &info, doc, a_data, b_data, rules, font, cw, num_a,
                                num_b, cache_a, cache_b,
                            );
                        }
                    }
                });
                // A manual scroll re-syncs "diff k / K" from the top visible
                // row; the frame that applied our own jump keeps the index it
                // set (the difference may not reach the top when the file ends
                // before the viewport does).
                let off_y = out.state.clamped_offset().y;
                if !d.jumped && (off_y - d.last_offset_y).abs() > 0.5 {
                    let top_row = (off_y / row_h).max(0.0) as usize;
                    d.pos = diff::current_change(&d.change_rows, top_row);
                }
                d.last_offset_y = off_y;
            });
    }

    fn body(&mut self, ui: &mut egui::Ui) {
        let subset = self.subset();
        let rows = subset
            .as_ref()
            .map(|s| s.len())
            .unwrap_or(self.total_lines);
        let row_h = self.row_height;
        let stick = self.follow && self.follow_state.pinned();
        // A click on the "N new lines" button (or follow being turned on) asks
        // for exactly one jump to the very bottom.
        let jump = self.follow
            && self.scroll_offset.is_none()
            && self.follow_state.take_resume();
        egui::CentralPanel::default()
            .frame(egui::Frame {
                fill: palette::BG,
                ..Default::default()
            })
            .show(ui, |ui| {
                if self.src.is_none() {
                    ui.centered_and_justified(|ui| {
                        ui.label(
                            egui::RichText::new(i18n::tr("body.drop"))
                                .color(palette::GUTTER)
                                .size(19.0),
                        );
                    });
                    return;
                }
                if rows == 0 {
                    let msg = if self.total_lines == 0 {
                        if self.index_done {
                            i18n::tr("body.empty_file")
                        } else {
                            i18n::tr("body.indexing")
                        }
                    } else {
                        i18n::tr("body.no_match")
                    };
                    ui.centered_and_justified(|ui| {
                        ui.label(egui::RichText::new(msg).color(palette::GUTTER).size(17.0));
                    });
                    return;
                }
                ui.spacing_mut().item_spacing.y = 0.0;
                // The gutter is painted at this fixed x, outside the scroll
                // offset, so it never moves sideways.
                let gutter_left = ui.max_rect().left();
                let gutter_w = self.gutter_width();
                // Estimated width of the longest line + gutter: the horizontal
                // scroll range. Never measured from galleys — the row cache
                // only holds what is on screen.
                let content_w = render::content_width(self.max_line_len, self.char_w, gutter_w);
                let mut area = egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .hscroll(true)
                    .stick_to_bottom(stick);
                if let Some(off) = self.scroll_offset {
                    area = area.vertical_scroll_offset(off);
                } else if jump {
                    // Exact bottom: the content is `rows * row_h` high (row
                    // spacing is zero, set above) and the viewport is exactly
                    // what the central panel has left, so this is the same
                    // `content - viewport` egui calls `max_offset`. Landing on
                    // it exactly (not a pixel past) is what puts egui's own
                    // `stick_to_bottom` back into its stuck state.
                    let bottom = (rows as f32 * row_h - ui.available_height()).max(0.0);
                    area = area.vertical_scroll_offset(bottom);
                }
                if let Some(line) = self.scroll_jump.take() {
                    // A map click / `--goto` wins over sticking: an explicit
                    // offset is honoured, and the follow state machine pauses
                    // by itself once it sees the viewport is no longer at the
                    // bottom.
                    let row = match &subset {
                        Some(s) => sidebar::row_of_line(s, line),
                        None => line.min(rows.saturating_sub(1)),
                    };
                    area = area.vertical_scroll_offset(row as f32 * row_h);
                    self.anchor_line = Some(line);
                    self.current_line = line;
                }
                if let Some(x) = self.h_target.take() {
                    area = area.horizontal_scroll_offset(x);
                }
                let out = area.show_rows(ui, row_h, rows, |ui, range| {
                        // Content wider than the viewport is what makes egui
                        // show the horizontal scroll bar and clamp the offset.
                        ui.set_min_width(content_w);
                        let first = range.start;
                        let end = range.end;
                        for row in range {
                            let line = match &subset {
                                Some(s) => match s.get(row) {
                                    Some(l) => *l,
                                    None => continue,
                                },
                                None => row,
                            };
                            self.paint_row(ui, line, gutter_left, gutter_w);
                        }
                        let top_line = subset
                            .as_ref()
                            .and_then(|s| s.get(first).copied())
                            .unwrap_or(first);
                        if self.follow {
                            // follow-tail leaves `current_line` alone
                        } else if let Some(anchor) = self.anchor_line {
                            // A jumped-to line stays current while it is visible
                            // (even when the scroll clamps it off the top edge).
                            let visible = match &subset {
                                Some(s) => s
                                    .binary_search(&anchor)
                                    .is_ok_and(|row| row >= first && row < end),
                                None => anchor >= first && anchor < end,
                            };
                            if visible {
                                self.current_line = anchor;
                            } else {
                                self.anchor_line = None;
                                self.current_line = top_line;
                            }
                        } else if self.current_line != top_line {
                            // status bar tracks the topmost visible row
                            self.current_line = top_line;
                        }
                        // The map marks this row whether following or not.
                        self.view_top_line = top_line;
                    });
                self.view_rows = (out.inner_rect.height() / row_h).ceil() as usize;
                // Remember the geometry; the offset is whatever egui ended up
                // with after wheel, scrollbar drag and the exact clamp.
                self.content_w = content_w;
                self.viewport_w = out.inner_rect.width();
                self.h_offset = render::clamp_h_offset(
                    out.state.clamped_offset().x,
                    content_w,
                    self.viewport_w,
                );
                if self.follow {
                    let max_offset = (out.content_size.y - out.inner_rect.height()).max(0.0);
                    self.follow_state.on_scroll(out.state.clamped_offset().y, max_offset, row_h);
                    if self.follow_state.button_visible() {
                        self.new_lines_button(ui);
                    }
                }
            });
    }

    /// Width of the line-number column in points.
    fn gutter_width(&self) -> f32 {
        self.num_width as f32 * self.char_w + 12.0
    }

    /// Zero the horizontal scroll position and ask the scroll area to apply it
    /// on the next frame (used when the file changes).
    fn reset_hscroll(&mut self) {
        self.h_offset = 0.0;
        self.h_target = Some(0.0);
    }

    /// Furthest the content can scroll sideways right now.
    fn hscroll_max(&self) -> f32 {
        (self.content_w - self.viewport_w).max(0.0)
    }

    /// Left/Right/Home/End scroll the content sideways. Skipped while a text
    /// field has focus, otherwise the same keys could not move a cursor.
    fn handle_hscroll_keys(&mut self, ctx: &egui::Context) {
        if self.src.is_none() || self.hscroll_max() <= 0.0 {
            return;
        }
        if ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        let step = self.char_w * HSCROLL_STEP_CHARS;
        let mut target = None;
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft)) {
            target = Some(self.h_offset - step);
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight)) {
            target = Some(self.h_offset + step);
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Home)) {
            target = Some(0.0);
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::End)) {
            target = Some(self.hscroll_max());
        }
        if let Some(x) = target {
            self.h_target = Some(render::clamp_h_offset(
                x,
                self.content_w,
                self.viewport_w,
            ));
        }
    }

    /// Floating "N new lines ↓" control in the bottom-right corner of the log
    /// view. It lives inside the central panel, so it never covers the status
    /// bar, and a click resumes tailing.
    fn new_lines_button(&mut self, ui: &mut egui::Ui) {
        let text = i18n::tr_args(
            "ui.follow_new",
            &[("count", &self.follow_state.new_lines().to_string())],
        );
        let pos = ui.max_rect().right_bottom() - egui::vec2(16.0, 16.0);
        let clicked = egui::Area::new(ui.make_persistent_id("follow_new_lines"))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::RIGHT_BOTTOM)
            .fixed_pos(pos)
            .show(ui.ctx(), |ui| {
                let resp = ui
                    .add(
                        egui::Button::new(egui::RichText::new(text).color(palette::TEXT))
                            .fill(palette::SELECTION)
                            .stroke(egui::Stroke::new(1.0, palette::GUTTER))
                            .corner_radius(12.0)
                            .min_size(egui::vec2(0.0, 26.0))
                            // The area sizes itself to the button, so wrapping would
                            // feed a narrower width back every frame and split the
                            // label across two lines.
                            .wrap_mode(egui::TextWrapMode::Extend),
                    )
                    .on_hover_text(i18n::tr("ui.follow_new_tip"));
                resp.clicked()
            })
            .inner;
        if clicked {
            self.follow_state.request_resume();
        }
    }

    /// Paint one visible row: background, cached galley at its horizontally
    /// scrolled x, then the line-number gutter over it at a fixed x.
    ///
    /// `gutter_left` is a screen coordinate that ignores the horizontal offset,
    /// `gutter_w` its width. The galley is never laid out here again for rows
    /// that are already cached, and its layout never depends on the offset —
    /// scrolling sideways only changes where it is painted.
    fn paint_row(&mut self, ui: &mut egui::Ui, line: usize, gutter_left: f32, gutter_w: f32) {
        let (rect, resp) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), self.row_height),
            egui::Sense::click(),
        );
        if !ui.is_rect_visible(rect) {
            return;
        }
        if resp.clicked() {
            self.toggle_detail(line);
        }
        let Some(src) = &self.src else { return };
        let idx = self.index.lock().unwrap();
        let Some((a_off, b_off)) = file::line_range(&src.data, &idx, src.enc, line) else {
            drop(idx);
            return;
        };
        drop(idx);

        let probe_end = b_off.min(a_off + levels::SCAN_LIMIT);
        let level = levels::classify(&src.data[a_off..probe_end]);
        let painter = ui.painter();
        // Row backgrounds span the visible viewport, not the scrolled content,
        // otherwise an ERROR tint would leave a gap on the left.
        let band = egui::Rect::from_x_y_ranges(ui.clip_rect().x_range(), rect.y_range());

        if level == Level::Error {
            painter.rect_filled(band, 0.0, palette::ERROR_ROW_BG);
            let bar = egui::Rect::from_min_size(band.left_top(), egui::vec2(3.0, band.height()));
            painter.rect_filled(bar, 0.0, palette::ERROR_BAR);
        } else if self.detail.line() == Some(line) {
            painter.rect_filled(band, 0.0, palette::DETAIL);
        } else if self.current_line == line {
            painter.rect_filled(band, 0.0, palette::SELECTION);
        }

        let galley = if let Some(g) = self.row_cache.get(line) {
            g
        } else {
            let text = src.enc.decode(&src.data[a_off..b_off]);
            let (shown, omitted) = render::truncate_for_display(&text);
            let runs = self.rules.runs(shown);
            let spans: Vec<(usize, usize)> = match (&self.matcher, self.ui.only_matching) {
                (Some(m), false) => m.spans(shown.as_bytes(), render::MAX_MATCH_SPANS),
                _ => Vec::new(),
            };
            let spec = RowSpec {
                line,
                text: shown,
                omitted,
                runs: &runs,
                rules: &self.rules,
                matches: &spans,
                font: self.font.clone(),
                base_color: palette::TEXT,
            };
            let g = render::layout_row(ui.ctx(), &spec);
            self.row_cache.put(line, g.clone());
            g
        };
        // `rect.left()` already carries the scroll offset (egui shifts the
        // content ui), so this is the plain `x - h_offset` placement.
        let content_left = rect.left() + gutter_w;
        ui.painter().galley(
            egui::pos2(content_left, rect.top()),
            galley,
            palette::TEXT,
        );

        // Fixed gutter, painted last so content sliding underneath is hidden.
        let gutter = egui::Rect::from_min_max(
            egui::pos2(gutter_left, rect.top()),
            egui::pos2(gutter_left + gutter_w, rect.bottom()),
        );
        let bg = if level == Level::Error {
            palette::ERROR_ROW_BG
        } else if self.detail.line() == Some(line) {
            palette::DETAIL
        } else if self.current_line == line {
            palette::SELECTION
        } else {
            palette::GUTTER_BG
        };
        ui.painter().rect_filled(gutter, 0.0, bg);
        ui.painter().text(
            egui::pos2(gutter_left + gutter_w - 6.0, rect.top()),
            egui::Align2::RIGHT_TOP,
            (line + 1).to_string(),
            self.font.clone(),
            palette::GUTTER,
        );
    }

    /// Open the detail tab for `line`, or close the selection when that row is
    /// already the selected one.
    fn toggle_detail(&mut self, line: usize) {
        self.detail.toggle(line);
        if self.detail.is_open() {
            self.refresh_detail_text();
            // Clicking a row is a request to read it: bring the detail tab up
            // (and the sidebar with it) instead of leaving the click invisible.
            if !self.sidebar.open || self.sidebar.tab != Tab::Detail {
                self.sidebar.show(Tab::Detail);
                self.save_sidebar();
            }
        } else {
            self.clear_detail();
        }
    }

    fn clear_detail(&mut self) {
        self.detail.close();
        self.detail_text.clear();
        self.detail_json = detail::JsonView::Invalid;
    }

    /// Re-decode the selected line in full (no 32 KiB cutoff) and parse it as
    /// JSON. Called when the selection moves, not every frame.
    fn refresh_detail_text(&mut self) {
        self.detail_text.clear();
        self.detail_json = detail::JsonView::Invalid;
        let Some(line) = self.detail.line() else {
            return;
        };
        let found = match &self.src {
            Some(src) => {
                let idx = self.index.lock().unwrap();
                detail::full_text(&src.data, &idx, src.enc, line)
            }
            None => None,
        };
        match found {
            Some(text) => {
                self.detail_json = detail::json_view(&text);
                self.detail_text = text;
            }
            // The line vanished (truncated/rotated file): drop the selection.
            None => self.clear_detail(),
        }
    }

    // -------------------------------------------------------------- sidebar

    fn toggle_sidebar(&mut self) {
        self.sidebar.toggle();
        self.save_sidebar();
    }

    fn show_sidebar(&mut self, tab: Tab) {
        self.sidebar.show(tab);
        self.save_sidebar();
    }

    /// `--goto N` (1-based): select and scroll there once the index reaches it.
    fn goto(&mut self, line: usize) {
        self.pending_select = Some(line.saturating_sub(1));
    }

    /// Persist open/tab/width. Called on user actions only, never per frame.
    fn save_sidebar(&mut self) {
        self.sidebar_width_dirty = false;
        let state = config::Sidebar {
            open: Some(self.sidebar.open),
            tab: Some(self.sidebar.tab.as_str().to_string()),
            width: Some(self.sidebar.width),
        };
        if let Err(e) = config::save_sidebar(&self.settings_path, &state) {
            self.notice = Some(i18n::tr_args(
                "notice.settings_failed",
                &[("error", &e.to_string())],
            ));
            self.notice_err = true;
        }
    }

    /// `--goto` runs before the index has resolved the line, so apply it on the
    /// first frame that can.
    fn resolve_pending_select(&mut self) {
        let Some(line) = self.pending_select else {
            return;
        };
        if line >= self.total_lines {
            return;
        }
        self.pending_select = None;
        self.detail.open(line);
        self.refresh_detail_text();
        self.follow_state.on_jump();
        self.scroll_jump = Some(line);
    }

    // -------------------------------------------- search nav / go to line

    fn open_goto(&mut self) {
        self.ui.goto_open = true;
        self.ui.goto_focus = true;
        self.ui.goto_error = None;
        self.ui.goto_input.clear();
    }

    fn close_goto(&mut self) {
        self.ui.goto_open = false;
        self.ui.goto_focus = false;
        self.ui.goto_error = None;
        self.ui.goto_input.clear();
        // Release the keyboard so arrows/Home/End scroll the log again.
        self.ctx.memory_mut(|m| m.stop_text_input());
    }

    fn confirm_goto(&mut self) {
        match nav::parse_line_number(&self.ui.goto_input, self.total_lines) {
            Ok(line) => {
                self.close_goto();
                self.jump_to_line(line);
            }
            Err(e) => self.ui.goto_error = Some(e),
        }
    }

    /// Make `line` (0-based) the current and selected row, scroll it into view
    /// and pause follow-tail. Shared by F3/Shift+F3 and Ctrl+G.
    fn jump_to_line(&mut self, line: usize) {
        if line >= self.total_lines {
            return;
        }
        let hidden = self
            .subset()
            .is_some_and(|s| s.binary_search(&line).is_err());
        self.follow_state.on_jump();
        self.current_line = line;
        self.anchor_line = Some(line);
        self.scroll_jump = Some(line);
        self.detail.open(line);
        self.refresh_detail_text();
        if hidden {
            self.notice = Some(i18n::tr_args(
                "notice.line_hidden",
                &[("line", &(line + 1).to_string())],
            ));
            self.notice_err = false;
        }
    }

    /// F3 (forward) / Shift+F3 (backward): step through the current hits with
    /// wrap-around. A no-op with a notice when there is nothing to step over.
    fn step_match(&mut self, ctx: &egui::Context, forward: bool) {
        if self.matcher.is_none() {
            self.notice = Some(i18n::tr("notice.no_search"));
            self.notice_err = false;
            return;
        }
        let len = self.result.as_ref().map_or(0, |r| r.len());
        if len == 0 {
            let key = if self.scan.is_some() {
                "notice.search_pending"
            } else {
                "notice.no_matches"
            };
            self.notice = Some(i18n::tr(key));
            self.notice_err = false;
            return;
        }
        let pos = if forward {
            nav::next_match(self.match_pos, len)
        } else {
            nav::prev_match(self.match_pos, len)
        };
        self.match_pos = pos;
        let Some(line) = pos.and_then(|i| self.result.as_ref()?.get(i).copied()) else {
            return;
        };
        self.jump_to_line(line);
        self.reveal_match_column(ctx, line);
    }

    /// Content x (points from the first character cell) of the first hit on
    /// `line`, measured in the log font so wide CJK glyphs are accounted for.
    fn match_column_x(&self, ctx: &egui::Context, line: usize) -> Option<f32> {
        let matcher = self.matcher.as_ref()?;
        let src = self.src.as_ref()?;
        let text = {
            let idx = self.index.lock().unwrap();
            let (a, b) = file::line_range(&src.data, &idx, src.enc, line)?;
            src.enc.decode(&src.data[a..b])
        };
        let (shown, _) = render::truncate_for_display(&text);
        let start = matcher.spans(shown.as_bytes(), 1).first()?.0;
        if !shown.is_char_boundary(start) {
            return None;
        }
        let prefix = shown[..start].to_string();
        let galley = ctx.fonts_mut(|f| f.layout_no_wrap(prefix, self.font.clone(), palette::TEXT));
        Some(galley.size().x)
    }

    /// Scroll sideways just enough to bring the hit column into view.
    fn reveal_match_column(&mut self, ctx: &egui::Context, line: usize) {
        let visible_w = self.viewport_w - self.gutter_width();
        if visible_w <= 0.0 {
            return;
        }
        let Some(x) = self.match_column_x(ctx, line) else {
            return;
        };
        let target = nav::reveal_x(self.h_offset, x, visible_w, self.char_w);
        let clamped = render::clamp_h_offset(target, self.content_w, self.viewport_w);
        if (clamped - self.h_offset).abs() > 0.5 {
            self.h_target = Some(clamped);
        }
    }

    /// Small overlay for Ctrl+G / clicking the status-bar line number.
    fn goto_window(&mut self, ctx: &egui::Context) {
        if !self.ui.goto_open {
            return;
        }
        let total = self.total_lines;
        let total_text = total.to_string();
        let mut confirm = false;
        let mut cancel = false;
        egui::Window::new(i18n::tr("goto.title"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(if total == 0 {
                        i18n::tr("goto.no_lines")
                    } else {
                        i18n::tr_args("goto.hint", &[("total", &total_text)])
                    });
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.ui.goto_input)
                            .id_salt("goto_line_input")
                            .desired_width(84.0)
                            .hint_text(i18n::tr("goto.input_hint")),
                    );
                    if self.ui.goto_focus {
                        resp.request_focus();
                        self.ui.goto_focus = false;
                    }
                    if resp.changed() {
                        self.ui.goto_error = None;
                    }
                    if ui.button(i18n::tr("goto.confirm")).clicked() {
                        confirm = true;
                    }
                    if ui.button(i18n::tr("goto.cancel")).clicked() {
                        cancel = true;
                    }
                });
                let error_color = egui::Color32::from_rgb(0xff, 0x8a, 0x8a);
                match self.ui.goto_error {
                    Some(nav::GotoError::NoLines) => {
                        ui.label(
                            egui::RichText::new(i18n::tr("goto.no_lines"))
                                .color(error_color)
                                .small(),
                        );
                    }
                    Some(_) => {
                        ui.label(
                            egui::RichText::new(i18n::tr_args(
                                "goto.invalid",
                                &[("total", &total_text)],
                            ))
                            .color(error_color)
                            .small(),
                        );
                    }
                    None => {
                        ui.label(
                            egui::RichText::new(i18n::tr("goto.keys_tip"))
                                .color(palette::GUTTER)
                                .small(),
                        );
                    }
                }
            });
        if cancel {
            self.close_goto();
        } else if confirm {
            self.confirm_goto();
        }
    }

    // -------------------------------------------------------- right sidebar

    /// The right panel: a tab strip, then either the density map or the detail
    /// of the selected line. Nothing is drawn while the sidebar is closed, so
    /// the log view keeps the full width.
    fn sidebar_ui(&mut self, ui: &mut egui::Ui) {
        if !self.sidebar.open {
            return;
        }
        let mut tab = self.sidebar.tab;
        let mut close = false;
        let resp = egui::Panel::right("sidebar")
            .resizable(true)
            .default_size(self.sidebar.width)
            .size_range(sidebar::WIDTH_MIN..=sidebar::WIDTH_MAX)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .selectable_label(tab == Tab::Map, i18n::tr("sidebar.map"))
                        .clicked()
                    {
                        tab = Tab::Map;
                    }
                    if ui
                        .selectable_label(tab == Tab::Detail, i18n::tr("sidebar.detail"))
                        .clicked()
                    {
                        tab = Tab::Detail;
                    }
                    // Pushed to the right edge so the tabs stay left-aligned.
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button("×")
                            .on_hover_text(i18n::tr("ui.sidebar_tip"))
                            .clicked()
                        {
                            close = true;
                        }
                    });
                });
                ui.separator();
                match tab {
                    Tab::Map => self.map_page(ui),
                    Tab::Detail => self.detail_page(ui),
                }
            });
        // A drag changes egui's own panel width, which is what comes back here.
        let width = sidebar::clamp_width(resp.response.rect.width());
        if (width - self.sidebar.width).abs() > 0.5 {
            self.sidebar.width = width;
            self.sidebar_width_dirty = true;
        }
        // Persist what the drag ended at: while the button is down only mark it
        // dirty (a write per frame of a drag is pointless), and write on the
        // first frame with the button up again.
        if self.sidebar_width_dirty && !ui.ctx().input(|i| i.pointer.primary_down()) {
            self.save_sidebar();
        }
        if tab != self.sidebar.tab {
            self.sidebar.set_tab(tab);
            self.save_sidebar();
        }
        if close {
            self.sidebar.open = false;
            self.save_sidebar();
        }
    }

    /// Density map: one row per bucket of the index, the visible range marked,
    /// and the level counts underneath.
    fn map_page(&mut self, ui: &mut egui::Ui) {
        // Aggregate under the lock, draw outside it. That is one addition per
        // index block, so even a 6.5 M-line file (~100 K blocks) costs a
        // fraction of a millisecond per frame — no cache, nothing to invalidate.
        let src_len = self.src.as_ref().map(|s| s.len);
        let (buckets, indexed_lines, covered) = {
            let g = self.index.lock().unwrap();
            let covered = match src_len {
                Some(len) => g.progress(len),
                None => 0.0,
            };
            (
                sidebar::aggregate(&g.block_levels),
                g.block_levels.len() * file::LINES_PER_BLOCK,
                covered,
            )
        };
        let height = (ui.available_height() - MAP_CHIPS_HEIGHT).max(80.0);
        let (rect, resp) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), height),
            egui::Sense::click_and_drag(),
        );
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 2.0, palette::BG);
        let covered_h = rect.height() * covered.clamp(0.0, 1.0);
        if buckets.is_empty() || indexed_lines == 0 {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                i18n::tr("map.empty"),
                egui::FontId::proportional(13.0),
                palette::GUTTER,
            );
        } else {
            // The indexed part of the map is what has data; the rest stays dark
            // until the index pass gets there, so the map never blocks a frame.
            let bucket_h = covered_h / buckets.len() as f32;
            for (i, b) in buckets.iter().enumerate() {
                let y0 = rect.top() + i as f32 * bucket_h;
                let y1 = (y0 + bucket_h.max(1.0)).min(rect.bottom());
                let lines = b.lines.max(1) as f32;
                let mut x = rect.left();
                // Stacked density: how much of the bucket is ERROR/WARN/INFO.
                for (n, color) in [
                    (b.error, palette::level(Level::Error)),
                    (b.warn, palette::level(Level::Warn)),
                    (b.info, palette::level(Level::Info)),
                ] {
                    if n == 0 {
                        continue;
                    }
                    let seg = (rect.width() * n as f32 / lines).min(rect.right() - x);
                    if seg <= 0.0 {
                        continue;
                    }
                    painter.rect_filled(
                        egui::Rect::from_min_max(egui::pos2(x, y0), egui::pos2(x + seg, y1)),
                        0.0,
                        color,
                    );
                    x += seg;
                }
            }
            // Where the log view is looking right now.
            let top = sidebar::line_fraction(self.view_top_line, indexed_lines, covered);
            let bottom = sidebar::line_fraction(
                self.view_top_line + self.view_rows.max(1),
                indexed_lines,
                covered,
            );
            let y0 = rect.top() + rect.height() * top;
            // A screenful of rows is a hairline on a big file, and at the very
            // top or bottom it would sit on the map's edge and disappear: keep
            // the marker at least 3 px tall and one pixel inside.
            let y0 = y0.clamp(rect.top() + 1.0, rect.bottom() - 4.0);
            let y1 = (rect.top() + rect.height() * bottom)
                .max(y0 + 3.0)
                .min(rect.bottom() - 1.0);
            painter.rect_stroke(
                egui::Rect::from_min_max(
                    egui::pos2(rect.left(), y0),
                    egui::pos2(rect.right(), y1),
                ),
                0.0,
                egui::Stroke::new(1.0, palette::TEXT),
                egui::StrokeKind::Inside,
            );
        }
        if resp.clicked() || resp.dragged() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let fraction = (pos.y - rect.top()) / rect.height().max(1.0);
                // An explicit jump overrides egui's stick-to-bottom, so the
                // follow state has to stop pinning first (same as a scroll).
                self.follow_state.on_jump();
                self.scroll_jump = Some(sidebar::line_at(fraction, indexed_lines, covered));
            }
        }
        ui.add_space(6.0);
        // Same chips as the filter bar, so a click here means exactly that.
        ui.horizontal_wrapped(|ui| {
            for l in levels::KNOWN {
                let i = l.idx();
                let text = egui::RichText::new(format!("{} {}", l.label(), self.counts.get(l)))
                    .color(if self.level_filter[i] {
                        palette::level(l)
                    } else {
                        palette::GUTTER
                    });
                if ui
                    .selectable_label(self.level_filter[i], text)
                    .on_hover_text(i18n::tr("map.level_tip"))
                    .clicked()
                {
                    self.level_filter[i] = !self.level_filter[i];
                    self.dirty = true;
                }
            }
        });
    }

    /// Detail of the selected line: its full text, plus the JSON fields when the
    /// line is structured.
    fn detail_page(&mut self, ui: &mut egui::Ui) {
        let Some(line) = self.detail.line() else {
            ui.add_space(8.0);
            ui.label(egui::RichText::new(i18n::tr("detail.empty")).color(palette::GUTTER));
            return;
        };
        let bytes = self.detail_text.len();
        let chars = self.detail_text.chars().count();
        let mut close = false;
        let mut copy = false;
        ui.horizontal_wrapped(|ui| {
            ui.label(
                egui::RichText::new(i18n::tr_args(
                    "detail.title",
                    &[("line", &(line + 1).to_string())],
                ))
                .strong(),
            );
            if ui.small_button(i18n::tr("detail.copy")).clicked() {
                copy = true;
            }
            if ui.small_button(i18n::tr("detail.close")).clicked() {
                close = true;
            }
        });
        ui.label(
            egui::RichText::new(i18n::tr_args(
                "detail.size",
                &[("bytes", &bytes.to_string()), ("chars", &chars.to_string())],
            ))
            .color(palette::GUTTER)
            .small(),
        );
        ui.separator();
        if self.detail_json == detail::JsonView::Invalid {
            ui.label(
                egui::RichText::new(i18n::tr("detail.not_json"))
                    .color(palette::GUTTER)
                    .small(),
            );
            ui.add_space(4.0);
        }
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // The whole line: no 32 KiB cutoff here, it is laid out once.
                ui.add(
                    egui::Label::new(egui::RichText::new(self.detail_text.as_str()).monospace())
                        .selectable(true)
                        .wrap(),
                );
                match &self.detail_json {
                    detail::JsonView::Object(fields) if !fields.is_empty() => {
                        ui.add_space(6.0);
                        ui.separator();
                        for field in fields {
                            json_field_row(ui, field);
                        }
                    }
                    detail::JsonView::Value(field) => {
                        ui.add_space(6.0);
                        ui.separator();
                        json_field_row(ui, field);
                    }
                    _ => {}
                }
            });
        if copy {
            ui.ctx().copy_text(self.detail_text.clone());
            self.notice = Some(i18n::tr("notice.copied"));
            self.notice_err = false;
        }
        if close {
            self.clear_detail();
        }
    }

    /// Dropped files go through the same [`App::open`] call as Ctrl+O, so the
    /// encoding detection, indexer and error notice are identical. Everything
    /// that is not a single file becomes one readable notice instead of a
    /// failed mmap: a folder, a missing path, or several files at once.
    fn handle_drop(&mut self, ctx: &egui::Context) {
        let items: Vec<drop::Dropped> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| drop::Dropped::of(f.path()))
                .collect()
        });
        match drop::plan(&items) {
            drop::Plan::Nothing => {}
            drop::Plan::Open { path, more: 0 } => {
                self.drop_notice = None;
                self.open(path);
            }
            drop::Plan::Open { path, more } => {
                let total = more + 1;
                self.open(path);
                self.drop_notice = Some(i18n::tr_args(
                    "status.drop_one",
                    &[("count", &total.to_string())],
                ));
            }
            drop::Plan::NotFile { path, kind } => {
                self.drop_notice = None;
                let key = match kind {
                    drop::Kind::Directory => "notice.drop_folder",
                    drop::Kind::File | drop::Kind::Other => "notice.drop_missing",
                };
                self.notice = Some(i18n::tr_args(
                    key,
                    &[("path", &path.display().to_string())],
                ));
                self.notice_err = true;
            }
        }
    }

    /// Visible feedback while a drag hovers the window. Platforms that report
    /// hover (X11/Wayland, macOS) get "release to open" before the drop; on
    /// Windows the WM_DROPFILES drop arrives at once, so this simply never
    /// shows there.
    fn drop_hover(&self, ctx: &egui::Context) {
        if ctx.input(|i| i.raw.hovered_files.is_empty()) {
            return;
        }
        let rect = ctx.viewport_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::unique("drop_hover"),
        ));
        painter.rect_filled(rect, 0.0, egui::Color32::from_black_alpha(170));
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            i18n::tr("body.release_to_open"),
            egui::FontId::proportional(24.0),
            palette::TEXT,
        );
    }

    fn handle_input(&mut self, ctx: &egui::Context) {
        self.handle_drop(ctx);
        let open = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::O));
        if open {
            if let Some(p) = rfd::FileDialog::new()
                .add_filter(
                    i18n::tr("ui.open.log_files"),
                    &["log", "txt", "jsonl", "out", "err", "trace"],
                )
                .add_filter(i18n::tr("ui.open.all_files"), &["*"])
                .pick_file()
            {
                self.open(p);
            }
        }
        if self.diff.is_some() {
            self.handle_diff_keys(ctx);
            return;
        }
        let find = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F));
        if find {
            if self.ui.goto_open {
                self.close_goto();
            }
            self.ui.focus_search = true;
        }
        let goto_key = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::G));
        if goto_key {
            if self.ui.goto_open {
                self.ui.goto_focus = true;
            } else {
                self.open_goto();
            }
        }
        if self.ui.goto_open {
            let enter = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
            if enter {
                self.confirm_goto();
            }
        }
        let reload = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::R));
        if reload {
            self.reload_rules();
        }
        let sidebar = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::CloseBracket));
        if sidebar {
            self.toggle_sidebar();
        }
        let esc = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        if esc {
            if self.ui.goto_open {
                self.close_goto();
            } else if self.detail.is_open() {
                self.clear_detail();
            } else if !self.ui.search.is_empty() {
                self.ui.search.clear();
                self.ui.only_matching = false;
                self.dirty = true;
            }
        }
        if !self.ui.goto_open {
            // Shift+F3 first: `consume_key` ignores extra Shift, so checking
            // plain F3 first would swallow Shift+F3 as "next".
            let prev = ctx.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, egui::Key::F3));
            if prev {
                self.step_match(ctx, false);
            } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F3)) {
                self.step_match(ctx, true);
            }
        }
        self.handle_hscroll_keys(ctx);
    }

    /// Keys that belong to the diff view: `F7` / `Shift+F7` step through the
    /// differences (Shift first — `consume_key` ignores extra modifiers), and
    /// `Ctrl+R` still reloads highlight rules.
    fn handle_diff_keys(&mut self, ctx: &egui::Context) {
        let prev = ctx.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, egui::Key::F7));
        if prev {
            self.step_diff(false);
        } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F7)) {
            self.step_diff(true);
        }
        let reload = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::R));
        if reload {
            self.reload_rules();
        }
    }
}

/// Gutter width of a diff pane, in points: digits × cell width + padding.
fn diff_gutter_w(num_w: usize, char_w: f32) -> f32 {
    num_w as f32 * char_w + 12.0
}

/// Paint one visible side-by-side row: changed-line backgrounds, the divider,
/// then each pane's gutter number and clipped text.
#[allow(clippy::too_many_arguments)]
fn draw_diff_row(
    ui: &egui::Ui,
    rect: egui::Rect,
    info: &diff::Row,
    doc: &DiffDoc,
    a_data: &[u8],
    b_data: &[u8],
    rules: &RuleSet,
    font: &egui::FontId,
    char_w: f32,
    num_w_a: usize,
    num_w_b: usize,
    cache_a: &mut RowCache,
    cache_b: &mut RowCache,
) {
    let split_x = rect.left() + (rect.width() * 0.5).floor();
    let left_pane = egui::Rect::from_min_max(
        rect.left_top(),
        egui::pos2((split_x - 1.0).max(rect.left()), rect.bottom()),
    );
    let right_pane = egui::Rect::from_min_max(
        egui::pos2((split_x + 1.0).min(rect.right()), rect.top()),
        rect.right_bottom(),
    );
    let painter = ui.painter();
    let left_changed = info.kind != RowKind::Equal && info.a.is_some();
    let right_changed = info.kind != RowKind::Equal && info.b.is_some();
    if left_changed {
        painter.rect_filled(left_pane, 0.0, palette::DIFF_DEL_BG);
        let bar =
            egui::Rect::from_min_size(left_pane.left_top(), egui::vec2(3.0, left_pane.height()));
        painter.rect_filled(bar, 0.0, palette::DIFF_DEL_BAR);
    }
    if right_changed {
        painter.rect_filled(right_pane, 0.0, palette::DIFF_ADD_BG);
        let bar =
            egui::Rect::from_min_size(right_pane.left_top(), egui::vec2(3.0, right_pane.height()));
        painter.rect_filled(bar, 0.0, palette::DIFF_ADD_BAR);
    }
    painter.rect_filled(
        egui::Rect::from_min_size(
            egui::pos2(split_x, rect.top()),
            egui::vec2(1.0, rect.height()),
        ),
        0.0,
        palette::DIVIDER,
    );
    if let Some(line) = info.a {
        if let Some(bytes) = doc.a_bytes(a_data, line) {
            paint_diff_side(
                ui,
                rect,
                left_pane.left(),
                left_pane.right(),
                diff_gutter_w(num_w_a, char_w),
                line,
                doc.a_enc,
                bytes,
                rules,
                font,
                cache_a,
                left_changed,
            );
        }
    }
    if let Some(line) = info.b {
        if let Some(bytes) = doc.b_bytes(b_data, line) {
            paint_diff_side(
                ui,
                rect,
                right_pane.left(),
                right_pane.right(),
                diff_gutter_w(num_w_b, char_w),
                line,
                doc.b_enc,
                bytes,
                rules,
                font,
                cache_b,
                right_changed,
            );
        }
    }
}

/// Paint one side of a diff row: the right-aligned line number in the gutter,
/// then the highlighted text clipped to the pane so it can never spill over
/// the divider. Lines are decoded and laid out only for the visible rows and
/// cached per side.
#[allow(clippy::too_many_arguments)]
fn paint_diff_side(
    ui: &egui::Ui,
    rect: egui::Rect,
    pane_left: f32,
    pane_right: f32,
    gutter_w: f32,
    line: usize,
    enc: Encoding,
    bytes: &[u8],
    rules: &RuleSet,
    font: &egui::FontId,
    cache: &mut RowCache,
    changed: bool,
) {
    ui.painter().text(
        egui::pos2(pane_left + gutter_w - 6.0, rect.top()),
        egui::Align2::RIGHT_TOP,
        (line + 1).to_string(),
        font.clone(),
        if changed {
            palette::TEXT
        } else {
            palette::GUTTER
        },
    );
    let galley = if let Some(g) = cache.get(line) {
        g
    } else {
        let text = enc.decode(bytes);
        let (shown, omitted) = render::truncate_for_display(&text);
        let runs = rules.runs(shown);
        let spec = RowSpec {
            line,
            text: shown,
            omitted,
            runs: &runs,
            rules,
            matches: &[],
            font: font.clone(),
            base_color: palette::TEXT,
        };
        let g = render::layout_row(ui.ctx(), &spec);
        cache.put(line, g.clone());
        g
    };
    let content_x = pane_left + gutter_w;
    if content_x >= pane_right {
        return;
    }
    let clip = egui::Rect::from_min_max(
        egui::pos2(content_x, rect.top()),
        egui::pos2(pane_right, rect.bottom()),
    );
    ui.painter().with_clip_rect(clip).galley(
        egui::pos2(content_x, rect.top()),
        galley,
        palette::TEXT,
    );
}

/// One `key / value` row of the detail tab. The value is selectable, and the
/// button copies it *complete* even when the shown text had to be cut.
fn json_field_row(ui: &mut egui::Ui, field: &detail::JsonField) {
    ui.horizontal_wrapped(|ui| {
        if !field.key.is_empty() {
            ui.label(
                egui::RichText::new(&field.key)
                    .strong()
                    .color(palette::level(Level::Info)),
            );
        }
        ui.add(
            egui::Label::new(egui::RichText::new(&field.display).monospace())
                .selectable(true)
                .wrap(),
        );
        if ui
            .small_button(i18n::tr("detail.copy"))
            .on_hover_text(i18n::tr("detail.copy_field_tip"))
            .clicked()
        {
            ui.ctx().copy_text(field.full.clone());
        }
    });
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.first_frame_ms.is_none() {
            let ms = self.t0.elapsed().as_secs_f64() * 1000.0;
            self.first_frame_ms = Some(ms);
            // Now the window width is known: a narrow window starts collapsed
            // unless the user saved an explicit preference.
            self.sidebar.open = sidebar::open_by_default(
                ctx.viewport_rect().width(),
                self.sidebar_saved_open,
            );
            if self.bench_window {
                println!("FIRST_FRAME_MS={ms:.1}");
                use std::io::Write;
                let _ = std::io::stdout().flush();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }

        self.handle_input(&ctx);
        self.refresh_if_grown(&ctx);
        self.poll_index();
        self.poll_diff(&ctx);
        self.resolve_pending_select();
        self.follow_state.on_grow(self.total_lines);
        if self.follow_state.take_truncation() {
            self.notice = Some(i18n::tr("notice.truncated"));
            self.notice_err = false;
        }
        if self.dirty {
            self.dirty = false;
            self.start_scan();
        }
        self.poll_scan(&ctx);

        if !self.index_done {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        if self.rss_at.elapsed() > Duration::from_millis(1000) {
            self.rss_at = Instant::now();
            self.rss_mb = rss::current_mb();
            self.private_mb = rss::private_mb();
        }

        self.step_scroll_bench(&ctx);
        if self.diff.is_some() {
            self.diff_top_bar(ui);
            self.diff_status_bar(ui);
            self.diff_body(ui);
        } else {
            self.top_bar(ui);
            self.filter_bar(ui);
            self.status_bar(ui);
            self.sidebar_ui(ui);
            self.body(ui);
        }
        self.goto_window(&ctx);
        self.drop_hover(&ctx);
    }
}
