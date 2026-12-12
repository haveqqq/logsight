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
/// in one frame would stall the UI.
pub const MAX_LINE_BYTES: usize = 8 * 1024;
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
    pub const TRUNC: Color32 = Color32::from_rgb(0x8a, 0x7a, 0x4a);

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
    pub num_width: usize,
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

/// Lay out one row: gutter (line number) + highlighted text + truncation note.
///
/// Sections are appended left to right, so this only ever walks the runs the
/// highlighter produced for the visible rows.
pub fn layout_row(ctx: &egui::Context, spec: &RowSpec<'_>) -> Arc<Galley> {
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    job.break_on_newline = false;
    job.halign = egui::Align::LEFT;

    let gutter = format!("{:>width$} ", spec.line + 1, width = spec.num_width);
    job.append(
        &gutter,
        0.0,
        TextFormat {
            font_id: spec.font.clone(),
            color: palette::GUTTER,
            ..Default::default()
        },
    );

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
}
