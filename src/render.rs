//! Virtual-row rendering: builds one egui `LayoutJob` per visible row and
//! keeps the resulting galleys in a bounded cache, so scrolling never
//! re-highlights or re-shapes a row that is already on screen (or about to
//! come back). Only rows in the scroll area's visible range are ever built.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontId, Galley};

use crate::highlight::{RuleSet, Run};

/// Lines longer than this are truncated for display: laying out a 10 MB line
/// in one frame would stall the UI. The detail panel is not affected — it shows
/// the full line and is only laid out for the one row that was opened.
pub const MAX_LINE_BYTES: usize = 32 * 1024;
/// Match spans highlighted per line (in-place search highlighting).
pub const MAX_MATCH_SPANS: usize = 256;
/// Cache capacity in rows (≈ 6 screens of 60 rows).
pub const ROW_CACHE_CAP: usize = 512;

pub mod palette {
    use crate::levels::Level;
    use egui::Color32;

    pub const BG: Color32 = Color32::from_rgb(0x1b, 0x1f, 0x24);
    pub const TEXT: Color32 = Color32::from_rgb(0xcf, 0xd6, 0xde);
    pub const GUTTER: Color32 = Color32::from_rgb(0x5c, 0x67, 0x73);
    pub const ERROR_ROW_BG: Color32 = Color32::from_rgb(0x3a, 0x1d, 0x22);
    pub const ERROR_BAR: Color32 = Color32::from_rgb(0xff, 0x6b, 0x81);
    pub const MATCH_BG: Color32 = Color32::from_rgb(0x5a, 0x4a, 0x12);
    pub const SELECTION: Color32 = Color32::from_rgb(0x2c, 0x38, 0x45);
    /// Row whose detail panel is open; brighter than the top-visible-row tint so
    /// the two are distinguishable.
    pub const DETAIL: Color32 = Color32::from_rgb(0x33, 0x4e, 0x63);
    pub const GUTTER_BG: Color32 = BG;
    pub const TRUNC: Color32 = Color32::from_rgb(0x8a, 0x7a, 0x4a);
    /// Diff view: a removed line keeps the ERROR red family so it reads the
    /// same as an error row does in the single-file view.
    pub const DIFF_DEL_BG: Color32 = ERROR_ROW_BG;
    pub const DIFF_DEL_BAR: Color32 = ERROR_BAR;
    /// Diff view: an added line gets a green of the same value range.
    pub const DIFF_ADD_BG: Color32 = Color32::from_rgb(0x1d, 0x38, 0x2a);
    pub const DIFF_ADD_BAR: Color32 = Color32::from_rgb(0x5f, 0xd0, 0x8f);
    /// Vertical divider between the two diff panes.
    pub const DIVIDER: Color32 = Color32::from_rgb(0x33, 0x3b, 0x45);

    pub fn level(l: Level) -> Color32 {
        match l {
            Level::Error => Color32::from_rgb(0xff, 0x6b, 0x81),
            Level::Warn => Color32::from_rgb(0xff, 0xd1, 0x66),
            Level::Info => Color32::from_rgb(0x56, 0xb6, 0xc2),
            Level::Debug => Color32::from_rgb(0x6b, 0x7a, 0x8f),
            Level::Trace => Color32::from_rgb(0x55, 0x60, 0x6e),
            Level::Unknown => Color32::from_rgb(0x9a, 0xa5, 0xb1),
        }
    }
}

/// FIFO-bounded galley cache. `epoch` is bumped whenever anything that affects
/// row layout changes (rules, filter, search), which invalidates all entries
/// without touching them.
pub struct RowCache {
    map: HashMap<u64, Arc<Galley>>,
    order: VecDeque<u64>,
    epoch: u64,
    pub hits: u64,
    pub misses: u64,
}

impl Default for RowCache {
    fn default() -> Self {
        RowCache {
            map: HashMap::new(),
            order: VecDeque::new(),
            epoch: 1,
            hits: 0,
            misses: 0,
        }
    }
}

impl RowCache {
    pub fn clear(&mut self) {
        self.map.clear();
        self.order.clear();
        self.epoch += 1;
        self.hits = 0;
        self.misses = 0;
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    fn key(&self, line: usize) -> u64 {
        (self.epoch << 44) | line as u64
    }

    pub fn get(&mut self, line: usize) -> Option<Arc<Galley>> {
        match self.map.get(&self.key(line)).cloned() {
            Some(g) => {
                self.hits += 1;
                Some(g)
            }
            None => {
                self.misses += 1;
                None
            }
        }
    }

    pub fn put(&mut self, line: usize, galley: Arc<Galley>) {
        let key = self.key(line);
        if self.map.insert(key, galley).is_none() {
            self.order.push_back(key);
            while self.order.len() > ROW_CACHE_CAP {
                if let Some(k) = self.order.pop_front() {
                    self.map.remove(&k);
                }
            }
        }
    }
}

pub struct RowSpec<'a> {
    pub line: usize,
    pub text: &'a str,
    /// bytes omitted from the end of a very long line
    pub omitted: Option<usize>,
    pub runs: &'a [Run],
    pub rules: &'a RuleSet,
    pub matches: &'a [(usize, usize)],
    pub font: FontId,
    pub base_color: Color32,
}

fn emphasize(color: Color32, bold: bool) -> Color32 {
    if !bold {
        return color;
    }
    // egui's bundled monospace has no bold face, so emphasis is expressed by
    // lifting the colour toward white instead of faking a stroke.
    Color32::from_rgb(
        (color.r() as u16 + (255 - color.r() as u16) / 3) as u8,
        (color.g() as u16 + (255 - color.g() as u16) / 3) as u8,
        (color.b() as u16 + (255 - color.b() as u16) / 3) as u8,
    )
}

/// Lay out the *text* of one row: highlighted runs + match spans + truncation
/// note. The line-number gutter is not part of the galley — it is painted at a
/// fixed x by the caller so it does not move when the content scrolls sideways.
///
/// Sections are appended left to right, so this only ever walks the runs the
/// highlighter produced for the visible rows.
///
/// The job never wraps (`max_width = INFINITY`), so a row is always exactly one
/// line high no matter how long the line is: horizontal scrolling handles the
/// overflow instead of re-flowing rows.
pub fn layout_row(ctx: &egui::Context, spec: &RowSpec<'_>) -> Arc<Galley> {
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    job.break_on_newline = false;
    job.halign = egui::Align::LEFT;

    let fmt_of = |rule: Option<u16>| {
        let r = spec.rules.style_of(rule);
        TextFormat {
            font_id: spec.font.clone(),
            color: emphasize(
                r.and_then(|r| r.color).unwrap_or(spec.base_color),
                r.map(|r| r.bold).unwrap_or(false),
            ),
            background: r.and_then(|r| r.background).unwrap_or(Color32::TRANSPARENT),
            ..Default::default()
        }
    };

    let text = spec.text;
    let clamps = |i: usize| i.min(text.len());
    for run in spec.runs {
        let (rs, re) = (clamps(run.start), clamps(run.end));
        if rs >= re {
            continue;
        }
        let base = fmt_of(run.rule);
        let mut pos = rs;
        for &(ms, me) in spec.matches {
            if me <= pos || ms >= re {
                continue;
            }
            let s = clamps(ms.max(pos));
            let e = clamps(me);
            if s > pos {
                job.append(&text[pos..s], 0.0, base.clone());
            }
            if e > s {
                let mut hit = base.clone();
                hit.background = palette::MATCH_BG;
                job.append(&text[s..e], 0.0, hit);
            }
            pos = e.max(pos);
        }
        if pos < re {
            job.append(&text[pos..re], 0.0, base);
        }
    }

    if let Some(omitted) = spec.omitted {
        let bytes = omitted.to_string();
        job.append(
            &crate::i18n::tr_args("view.truncated", &[("bytes", &bytes)]),
            0.0,
            TextFormat {
                font_id: spec.font.clone(),
                color: palette::TRUNC,
                ..Default::default()
            },
        );
    }

    ctx.fonts_mut(|f| f.layout_job(job))
}

/// Char-boundary-safe truncation of a decoded line.
pub fn truncate_for_display(text: &str) -> (&str, Option<usize>) {
    if text.len() <= MAX_LINE_BYTES {
        return (text, None);
    }
    let mut cut = MAX_LINE_BYTES;
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }
    (&text[..cut], Some(text.len() - cut))
}

/// Slice of the longest line that can actually appear in a row, i.e. the part
/// the horizontal scroll range has to cover. Scrolling past the 32 KiB cutoff
/// would only reveal empty space.
pub fn scrollable_len(max_line_len: usize) -> usize {
    max_line_len.min(MAX_LINE_BYTES)
}

/// Estimated width of the scrolled content, in points.
///
/// One monospace cell per byte is deliberately an overestimate: UTF-8 CJK is
/// three bytes for two cells, UTF-16 even adds NUL bytes. Overshooting costs a
/// few pixels of empty space at the far right; undershooting would hide the end
/// of the longest line.
///
/// The only real padding is the "… (+N bytes not shown)" note, and only files
/// that actually have a line past the display cutoff get it — otherwise
/// scrolling to the far right would land on empty space instead of the end of
/// the text.
pub fn content_width(max_line_len: usize, char_w: f32, gutter_w: f32) -> f32 {
    let pad = if max_line_len > MAX_LINE_BYTES {
        char_w * 48.0
    } else {
        char_w
    };
    gutter_w + scrollable_len(max_line_len) as f32 * char_w + pad
}

/// Keep a horizontal offset inside the scrollable range. `content_w` narrower
/// than the viewport (a short file) pins the offset to zero instead of going
/// negative.
pub fn clamp_h_offset(offset: f32, content_w: f32, viewport_w: f32) -> f32 {
    let max = (content_w - viewport_w).max(0.0);
    if !offset.is_finite() {
        return 0.0;
    }
    offset.clamp(0.0, max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncation_is_utf8_safe() {
        let mut s = "a".repeat(MAX_LINE_BYTES - 1);
        s.push('中'); // 3 bytes, straddles the cut
        let (head, omitted) = truncate_for_display(&s);
        assert!(head.len() <= MAX_LINE_BYTES);
        assert!(omitted.is_some());
        assert!(head.is_char_boundary(head.len()));
    }

    #[test]
    fn short_lines_are_untouched() {
        let (head, omitted) = truncate_for_display("hello");
        assert_eq!(head, "hello");
        assert!(omitted.is_none());
    }

    #[test]
    fn keys_change_with_epoch() {
        let mut c = RowCache::default();
        let a = c.key(7);
        assert_eq!(a, c.key(7));
        c.clear();
        assert_ne!(a, c.key(7));
        assert_eq!(c.len(), 0);
    }

    #[test]
    fn display_limit_is_32_kib() {
        assert_eq!(MAX_LINE_BYTES, 32 * 1024);
        let long = "x".repeat(MAX_LINE_BYTES + 5);
        let (head, omitted) = truncate_for_display(&long);
        assert_eq!(head.len(), MAX_LINE_BYTES);
        assert_eq!(omitted, Some(5));
    }

    #[test]
    fn content_width_estimates_from_max_line_len() {
        let (char_w, gutter) = (7.0f32, 54.0f32);
        let short = content_width(10, char_w, gutter);
        let long = content_width(1000, char_w, gutter);
        // a couple of pixels of slack so the last glyph is not flush
        assert_eq!(short, gutter + 70.0 + char_w);
        assert_eq!(long, gutter + 7000.0 + char_w);
        assert!(long > short);
        // A line longer than the display cutoff is clipped, so the truncation
        // note needs room — and the scroll range stops at the cutoff, not at the
        // line's real length.
        assert_eq!(
            content_width(10 * MAX_LINE_BYTES, char_w, gutter),
            gutter + MAX_LINE_BYTES as f32 * char_w + char_w * 48.0
        );
    }

    #[test]
    fn horizontal_offset_is_clamped_to_the_scroll_range() {
        // 1000 px of content in a 400 px viewport: 0..=600
        assert_eq!(clamp_h_offset(-5.0, 1000.0, 400.0), 0.0);
        assert_eq!(clamp_h_offset(0.0, 1000.0, 400.0), 0.0);
        assert_eq!(clamp_h_offset(250.0, 1000.0, 400.0), 250.0);
        assert_eq!(clamp_h_offset(9999.0, 1000.0, 400.0), 600.0);
        // Content narrower than the viewport never scrolls.
        assert_eq!(clamp_h_offset(50.0, 300.0, 400.0), 0.0);
        assert_eq!(clamp_h_offset(f32::NAN, 1000.0, 400.0), 0.0);
    }
}
