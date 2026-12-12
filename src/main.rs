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

use logsight::detail::{self, DetailState};
use logsight::file::{self, Encoding, Indexer, LineIndex, Refresh, Source};
use logsight::follow::FollowState;
use logsight::highlight::RuleSet;
use logsight::levels::{self, Level, COUNT};
use logsight::render::{self, palette, RowCache, RowSpec};
use logsight::search::{Matcher, Query, ScanCtl};
use logsight::{config, fonts, i18n};

#[derive(Parser, Debug)]
#[command(
    name = "logsight",
    version,
    about = "Fast read-only viewer for very large log files"
)]
struct Cli {
    /// Log file to open
    file: Option<PathBuf>,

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

    let rules = RuleSet::load(config_path.as_deref());

    let target = cli.bench_window.clone().or(cli.file.clone());
    let bench_window = cli.bench_window.is_some();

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
            if let Some(path) = target.clone() {
                app.open(path);
            }
            if cli.follow {
                app.set_follow(true);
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

/// A writer can fire notify events every millisecond. Re-map the file and
/// extend the index at most this often, folding everything that piled up into
/// one pass instead of re-mapping and re-laying out once per event.
const GROWTH_INTERVAL: Duration = Duration::from_millis(50);

/// Height of the line-detail panel (spec: 220–260 px).
const DETAIL_HEIGHT: f32 = 240.0;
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
    rss_mb: Option<f64>,
    private_mb: Option<f64>,
    rss_at: Instant,
    notice: Option<String>,
    notice_err: bool,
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
        App {
            t0,
            ctx: cc.egui_ctx.clone(),
            bench_window,
            scroll_bench: None,
            scroll_offset: None,
            first_frame_ms: None,
            src: None,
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
            language,
            enc_choice: None,
            ui: Ui::default(),
            matcher: None,
            matcher_error: None,
            level_filter: [true; COUNT],
            scan: None,
            result: None,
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
            rss_mb: None,
            private_mb: None,
            rss_at: Instant::now(),
            notice: None,
            notice_err: false,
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

    fn open(&mut self, path: PathBuf) {
        // Dropping the indexer joins its thread before the mapping goes away.
        self.indexer = None;
        self.scan = None;
        self.result = None;
        self.matcher = None;
        self.dirty = true;
        self.current_line = 0;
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
        self.detail.close();
        self.detail_text.clear();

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

    /// Switch the UI language, persist the setting, and drop cached row
    /// galleys (the truncation note is translated and lives in them).
    fn set_language(&mut self, setting: String) {
        i18n::set_language(&setting);
        let display = i18n::language_name(&setting);
        self.language = setting.clone();
        self.row_cache.clear();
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
                self.max_line_len = 0;
                self.reset_hscroll();
                self.detail.close();
                self.detail_text.clear();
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
                let now = (self.ui.search.clone(), self.ui.case_sensitive, self.ui.regex);
                if now != prev {
                    self.dirty = true;
                }
                if resp.changed() {
                    self.dirty = true;
                }
                ui.separator();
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
            });
        });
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
                ui.label(pos);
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
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(i18n::tr("status.shortcuts"))
                            .color(palette::GUTTER)
                            .small(),
                    );
                });
            });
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
                if let Some(x) = self.h_target.take() {
                    area = area.horizontal_scroll_offset(x);
                }
                let out = area.show_rows(ui, row_h, rows, |ui, range| {
                        // Content wider than the viewport is what makes egui
                        // show the horizontal scroll bar and clamp the offset.
                        ui.set_min_width(content_w);
                        let first = range.start;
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
                        if self.current_line != first && !self.follow {
                            // status bar tracks the topmost visible row
                            self.current_line = subset
                                .as_ref()
                                .and_then(|s| s.get(first).copied())
                                .unwrap_or(first);
                        }
                    });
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

    /// Open the detail panel for `line`, or close it when that row is already
    /// the selected one.
    fn toggle_detail(&mut self, line: usize) {
        self.detail.toggle(line);
        if self.detail.is_open() {
            self.refresh_detail_text();
        } else {
            self.detail_text.clear();
        }
    }

    /// Re-decode the selected line in full (no 32 KiB cutoff). Called when the
    /// selection moves, not every frame.
    fn refresh_detail_text(&mut self) {
        self.detail_text.clear();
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
            Some(text) => self.detail_text = text,
            // The line vanished (truncated/rotated file): drop the panel.
            None => self.detail.close(),
        }
    }

    /// Bottom panel with the full text of the clicked row: wrapped, selectable,
    /// with Copy and Close buttons.
    fn detail_panel(&mut self, ui: &mut egui::Ui) {
        let Some(line) = self.detail.line() else {
            return;
        };
        let bytes = self.detail_text.len();
        let chars = self.detail_text.chars().count();
        let mut close = false;
        let mut copy = false;
        egui::Panel::bottom("detail")
            .exact_size(DETAIL_HEIGHT)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(i18n::tr_args(
                            "detail.title",
                            &[("line", &(line + 1).to_string())],
                        ))
                        .strong(),
                    );
                    ui.label(
                        egui::RichText::new(i18n::tr_args(
                            "detail.size",
                            &[("bytes", &bytes.to_string()), ("chars", &chars.to_string())],
                        ))
                        .color(palette::GUTTER)
                        .small(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(i18n::tr("detail.close")).clicked() {
                            close = true;
                        }
                        if ui.button(i18n::tr("detail.copy")).clicked() {
                            copy = true;
                        }
                    });
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(self.detail_text.as_str()).monospace(),
                            )
                            .selectable(true)
                            .wrap(),
                        );
                    });
            });
        if copy {
            ui.ctx().copy_text(self.detail_text.clone());
            self.notice = Some(i18n::tr("notice.copied"));
            self.notice_err = false;
        }
        if close {
            self.detail.close();
            self.detail_text.clear();
        }
    }

    fn handle_input(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        if let Some(p) = dropped.into_iter().next() {
            self.open(p);
        }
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
        let find = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F));
        if find {
            self.ui.focus_search = true;
        }
        let reload = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::R));
        if reload {
            self.reload_rules();
        }
        let esc = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        if esc {
            if self.detail.is_open() {
                self.detail.close();
                self.detail_text.clear();
            } else if !self.ui.search.is_empty() {
                self.ui.search.clear();
                self.ui.only_matching = false;
                self.dirty = true;
            }
        }
        self.handle_hscroll_keys(ctx);
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.first_frame_ms.is_none() {
            let ms = self.t0.elapsed().as_secs_f64() * 1000.0;
            self.first_frame_ms = Some(ms);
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
        self.top_bar(ui);
        self.filter_bar(ui);
        self.status_bar(ui);
        self.detail_panel(ui);
        self.body(ui);
    }
}
