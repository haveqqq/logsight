//! Right sidebar: state, and the geometry of the density map.
//!
//! Everything the panel needs to *decide* lives here — which tab, how wide, how
//! blocks shrink into map rows, what a click on the map means — so it is
//! unit-testable without a window. Drawing stays in `main.rs`.
//!
//! The map never reads the file: the index pass already classified every line,
//! and [`crate::file::BlockLevels`] keeps the per-block ERROR/WARN/INFO counts
//! it found. [`aggregate`] squashes those into at most [`MAX_BUCKETS`] rows.

use crate::file::{BlockLevels, LINES_PER_BLOCK};

/// Default panel width in points.
pub const WIDTH_DEFAULT: f32 = 320.0;
pub const WIDTH_MIN: f32 = 240.0;
pub const WIDTH_MAX: f32 = 480.0;
/// Below this window width the sidebar starts collapsed: a 320 pt column on a
/// 800 pt window would eat 40 % of the log.
pub const NARROW_WINDOW: f32 = 900.0;
/// Rows the map can draw. More rows than pixels would only alias.
pub const MAX_BUCKETS: usize = 400;

/// Which page of the sidebar is showing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Map,
    Detail,
}

impl Tab {
    /// Persisted name (`sidebar_tab`).
    pub const fn as_str(self) -> &'static str {
        match self {
            Tab::Map => "map",
            Tab::Detail => "detail",
        }
    }

    pub fn parse(s: &str) -> Option<Tab> {
        match s.trim().to_ascii_lowercase().as_str() {
            "map" => Some(Tab::Map),
            "detail" => Some(Tab::Detail),
            _ => None,
        }
    }
}

/// Persisted/open state of the sidebar. The live width is owned by egui's panel
/// state; `width` is what was remembered from it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    pub open: bool,
    pub tab: Tab,
    pub width: f32,
}

impl Default for State {
    fn default() -> Self {
        State {
            open: false,
            tab: Tab::default(),
            width: WIDTH_DEFAULT,
        }
    }
}

impl State {
    pub const fn new() -> Self {
        State {
            open: false,
            tab: Tab::Map,
            width: WIDTH_DEFAULT,
        }
    }

    /// Restore from settings; a window too narrow to hold a column starts
    /// collapsed unless the user explicitly left it open.
    pub fn restore(
        saved_open: Option<bool>,
        saved_tab: Option<Tab>,
        width: f32,
        window_w: f32,
    ) -> State {
        State {
            open: open_by_default(window_w, saved_open),
            tab: saved_tab.unwrap_or_default(),
            width: clamp_width(width),
        }
    }

    pub fn toggle(&mut self) {
        self.open = !self.open;
    }

    pub fn show(&mut self, tab: Tab) {
        self.open = true;
        self.tab = tab;
    }

    pub fn set_tab(&mut self, tab: Tab) {
        self.tab = tab;
    }
}

/// A sidebar nobody has an opinion about is open only on a wide window.
pub fn open_by_default(window_width: f32, saved: Option<bool>) -> bool {
    saved.unwrap_or(window_width >= NARROW_WINDOW)
}

/// Keep the panel width inside its grip range. A garbage value from the config
/// file falls back to the default instead of producing a zero-width column.
pub fn clamp_width(w: f32) -> f32 {
    if !w.is_finite() {
        return WIDTH_DEFAULT;
    }
    w.clamp(WIDTH_MIN, WIDTH_MAX)
}

/// One drawable row of the density map.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bucket {
    pub error: u32,
    pub warn: u32,
    pub info: u32,
    /// Lines the bucket covers, so the UI can show density rather than a count
    /// that depends on how many blocks landed in it.
    pub lines: u32,
}

impl Bucket {
    pub fn marked(&self) -> u32 {
        self.error + self.warn + self.info
    }
}

/// Shrink `blocks` (one per [`LINES_PER_BLOCK`] lines) to at most [`MAX_BUCKETS`]
/// buckets, preserving order. Blocks are contiguous, so every bucket gets a
/// non-empty, non-overlapping slice of them.
pub fn aggregate(blocks: &[BlockLevels]) -> Vec<Bucket> {
    let n = blocks.len().min(MAX_BUCKETS);
    if n == 0 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let a = i * blocks.len() / n;
        let b = (i + 1) * blocks.len() / n;
        let mut bucket = Bucket::default();
        for blk in &blocks[a..b] {
            bucket.error += blk.error as u32;
            bucket.warn += blk.warn as u32;
            bucket.info += blk.info as u32;
        }
        bucket.lines = (b - a) as u32 * LINES_PER_BLOCK as u32;
        out.push(bucket);
    }
    out
}

/// Line under a click at `fraction` of the map height (`0.0` top, `1.0` bottom).
///
/// `covered` is the fraction of the map the index has reached, so those rows are
/// the only ones that can answer; a click below them lands on the last indexed
/// line instead of a line that does not exist yet.
pub fn line_at(fraction: f32, indexed_lines: usize, covered: f32) -> usize {
    if indexed_lines == 0 || !fraction.is_finite() {
        return 0;
    }
    let covered = if covered.is_finite() {
        covered.clamp(0.0, 1.0)
    } else {
        1.0
    };
    if covered <= 0.0 {
        return 0;
    }
    let f = (fraction.clamp(0.0, 1.0) / covered).clamp(0.0, 1.0);
    ((f * indexed_lines as f32) as usize).min(indexed_lines - 1)
}

/// Position of `line` on the map as a fraction of its height (`0.0` top,
/// `1.0` bottom).
pub fn line_fraction(line: usize, indexed_lines: usize, covered: f32) -> f32 {
    if indexed_lines == 0 {
        return 0.0;
    }
    let covered = if covered.is_finite() {
        covered.clamp(0.0, 1.0)
    } else {
        1.0
    };
    (line.min(indexed_lines) as f32 / indexed_lines as f32) * covered
}

/// Row of `line` in a filtered view (`subset` holds ascending line numbers).
/// A line the filter hides maps to the first visible row at or after it, and a
/// line past the end to the last row.
pub fn row_of_line(subset: &[usize], line: usize) -> usize {
    match subset.binary_search(&line) {
        Ok(row) => row,
        Err(row) => row.min(subset.len().saturating_sub(1)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::levels::Level;

    fn blocks(spec: &[(u8, u8, u8)]) -> Vec<BlockLevels> {
        spec.iter()
            .map(|&(error, warn, info)| BlockLevels { error, warn, info })
            .collect()
    }

    #[test]
    fn tabs_round_trip_through_their_persisted_name() {
        for tab in [Tab::Map, Tab::Detail] {
            assert_eq!(Tab::parse(tab.as_str()), Some(tab));
        }
        assert_eq!(Tab::parse("Map"), Some(Tab::Map));
        assert_eq!(Tab::parse(" detail "), Some(Tab::Detail));
        assert_eq!(Tab::parse("nope"), None);
        assert_eq!(Tab::default(), Tab::Map);
    }

    #[test]
    fn the_panel_remembers_the_tab_while_it_is_toggled() {
        let mut s = State::new();
        assert!(!s.open);
        assert_eq!(s.tab, Tab::Map);

        s.set_tab(Tab::Detail);
        s.toggle();
        assert!(s.open);
        assert_eq!(s.tab, Tab::Detail, "opening keeps the chosen tab");
        s.toggle();
        assert!(!s.open);
        assert_eq!(s.tab, Tab::Detail, "closing keeps the chosen tab");

        // Clicking a row opens the panel straight on the detail tab.
        s.show(Tab::Detail);
        assert!(s.open);
        s.set_tab(Tab::Map);
        s.show(Tab::Detail);
        assert_eq!(s.tab, Tab::Detail);
    }

    #[test]
    fn width_is_clamped_to_its_grip_range() {
        assert_eq!(clamp_width(WIDTH_DEFAULT), WIDTH_DEFAULT);
        assert_eq!(clamp_width(10.0), WIDTH_MIN);
        assert_eq!(clamp_width(10_000.0), WIDTH_MAX);
        assert_eq!(clamp_width(300.0), 300.0);
        assert_eq!(clamp_width(f32::NAN), WIDTH_DEFAULT);
        assert_eq!(clamp_width(f32::INFINITY), WIDTH_DEFAULT);
        // Windows narrower than the range can happen; they still clamp.
        assert_eq!(clamp_width(f32::MIN_POSITIVE), WIDTH_MIN);
    }

    #[test]
    fn a_narrow_window_starts_collapsed_unless_asked_otherwise() {
        assert!(open_by_default(1280.0, None));
        assert!(open_by_default(NARROW_WINDOW, None));
        assert!(!open_by_default(800.0, None));
        // An explicit preference beats the window width, both ways.
        assert!(open_by_default(700.0, Some(true)));
        assert!(!open_by_default(1600.0, Some(false)));
        // Restoring keeps the remembered tab and width.
        let s = State::restore(Some(true), Some(Tab::Detail), 400.0, 700.0);
        assert!(s.open);
        assert_eq!(s.tab, Tab::Detail);
        assert_eq!(s.width, 400.0);
        let s = State::restore(None, None, f32::NAN, 640.0);
        assert!(!s.open);
        assert_eq!(s.tab, Tab::Map);
        assert_eq!(s.width, WIDTH_DEFAULT);
    }

    #[test]
    fn aggregation_keeps_every_block_and_makes_at_most_400_buckets() {
        // Fewer blocks than buckets: one bucket per block.
        let few = blocks(&[(0, 0, 5), (1, 0, 0), (0, 2, 0)]);
        let out = aggregate(&few);
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].info, 5);
        assert_eq!(out[1].error, 1);
        assert_eq!(out[2].warn, 2);
        assert_eq!(out[0].lines, 64);

        // Many blocks: exactly MAX_BUCKETS buckets, no block dropped.
        let many: Vec<BlockLevels> = (0..1000)
            .map(|i| BlockLevels {
                error: (i % 2) as u8,
                warn: 1,
                info: 3,
            })
            .collect();
        let out = aggregate(&many);
        assert_eq!(out.len(), MAX_BUCKETS);
        let sum = |f: fn(&Bucket) -> u32| out.iter().map(f).sum::<u32>();
        assert_eq!(sum(|b| b.error), 500, "every error block is counted once");
        assert_eq!(sum(|b| b.warn), 1000);
        assert_eq!(sum(|b| b.info), 3000);
        assert_eq!(sum(|b| b.lines), 1000 * 64);
        // 1000 blocks over 400 buckets: 2 or 3 blocks each, never empty.
        assert!(out.iter().all(|b| matches!(b.lines, 128 | 192)));
        // Order is preserved: the first bucket holds the first blocks.
        assert_eq!(out[0].warn, 2);
        assert_eq!(out[MAX_BUCKETS - 1].warn, 3);

        assert!(aggregate(&[]).is_empty());
        // Marked counts never exceed the lines they cover (u8 per block).
        let full = blocks(&[(64, 0, 0)]);
        assert_eq!(aggregate(&full)[0].marked(), 64);
    }

    #[test]
    fn a_click_on_the_map_maps_to_a_line() {
        // Complete index: the middle of the map is the middle of the file.
        assert_eq!(line_at(0.0, 1000, 1.0), 0);
        assert_eq!(line_at(0.5, 1000, 1.0), 500);
        assert_eq!(line_at(1.0, 1000, 1.0), 999);
        // Half indexed: the top half of the map is the whole indexed range,
        // and a click below it lands on the last known line.
        assert_eq!(line_at(0.25, 1000, 0.5), 500);
        assert_eq!(line_at(0.5, 1000, 0.5), 999);
        assert_eq!(line_at(0.9, 1000, 0.5), 999);
        // Degenerate input never panics or points outside the file.
        assert_eq!(line_at(0.5, 0, 1.0), 0);
        assert_eq!(line_at(f32::NAN, 10, 1.0), 0);
        assert_eq!(line_at(-3.0, 100, 1.0), 0);
        assert_eq!(line_at(3.0, 100, 1.0), 99);
        assert_eq!(line_at(0.5, 100, 0.0), 0);
        assert_eq!(line_at(0.5, 100, f32::NAN), 50);
    }

    #[test]
    fn the_viewport_marker_maps_a_line_back_onto_the_map() {
        assert_eq!(line_fraction(0, 1000, 1.0), 0.0);
        assert_eq!(line_fraction(500, 1000, 1.0), 0.5);
        assert_eq!(line_fraction(1000, 1000, 1.0), 1.0);
        assert_eq!(line_fraction(500, 1000, 0.5), 0.25);
        assert_eq!(line_fraction(500, 0, 1.0), 0.0);
        // Round trip: the map top of a line is where clicking there jumps to.
        for line in [0usize, 1, 250, 999] {
            let f = line_fraction(line, 1000, 1.0);
            assert!(line_at(f, 1000, 1.0) <= line, "{line} at {f}");
        }
    }

    #[test]
    fn a_filtered_view_finds_the_nearest_row() {
        // No filter: row == line.
        let all: Vec<usize> = (0..10).collect();
        assert_eq!(row_of_line(&all, 7), 7);
        // Filtered: 2, 5, 9 are the only visible lines.
        let subset = [2usize, 5, 9];
        assert_eq!(row_of_line(&subset, 2), 0);
        assert_eq!(row_of_line(&subset, 5), 1);
        assert_eq!(row_of_line(&subset, 9), 2);
        assert_eq!(row_of_line(&subset, 0), 0, "before the first row");
        assert_eq!(
            row_of_line(&subset, 6),
            2,
            "hidden line -> the next visible row"
        );
        assert_eq!(row_of_line(&subset, 3), 1);
        assert_eq!(row_of_line(&subset, 999), 2, "past the last row");
        assert_eq!(row_of_line(&[], 4), 0, "empty view has one row: zero");
    }

    #[test]
    fn block_levels_count_each_level_separately() {
        let mut b = BlockLevels::default();
        for l in [
            Level::Error,
            Level::Error,
            Level::Warn,
            Level::Info,
            Level::Debug,
        ] {
            b.add(l);
        }
        assert_eq!(b.get(Level::Error), 2);
        assert_eq!(b.get(Level::Warn), 1);
        assert_eq!(b.get(Level::Info), 1);
        assert_eq!(b.get(Level::Debug), 0, "DEBUG is not a map colour");
        b.sub(Level::Error);
        assert_eq!(b.get(Level::Error), 1);
        b.sub(Level::Error);
        b.sub(Level::Error);
        assert_eq!(b.get(Level::Error), 0, "saturating, never underflows");
    }
}
