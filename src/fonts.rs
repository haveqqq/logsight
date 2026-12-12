//! Embedded and system fonts.
//!
//! Log text uses the bundled Noto Sans Mono CJK SC **Medium** (OFL 1.1): the
//! Latin/Cyrillic half-widths are one cell and the CJK glyphs are two, so log
//! columns stay aligned whichever script a line uses. The Medium weight is a
//! `wght=500` instance of the upstream variable font — one step up from
//! Regular, which reads thin at 13–14 pt. See `assets/fonts/LICENSE`.
//!
//! UI text uses the platform's proportional CJK sans (Microsoft YaHei,
//! PingFang, Noto Sans CJK) when one is installed at a known path; if none can
//! be read the bundled monospace face is used instead, so the UI always
//! renders. System font *files* are read at startup and never shipped.
//!
//! egui's own fonts stay behind both as fallbacks (symbols, emoji, anything
//! the faces above do not cover). Known gaps: README "Known limitations".

use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::{FontData, FontDefinitions, FontFamily};

/// Bundled Noto Sans Mono CJK SC Medium (OFL 1.1), see `assets/fonts/LICENSE`.
pub const MONO_CJK: &[u8] = include_bytes!("../assets/fonts/NotoSansMonoCJKsc-Medium.otf");
const MONO_CJK_KEY: &str = "noto-sans-mono-cjk-sc-medium";
const SYSTEM_UI_KEY: &str = "system-ui";

/// Size of a log row, in points. One step up from egui's default 13 so digits
/// and letters stop looking thin; `row_height` is derived from the font
/// metrics at this size, never hard-coded.
pub const LOG_FONT_SIZE: f32 = 14.0;

/// Register the bundled face (both families) and, if available, the system UI
/// face in front of `Proportional`. Also bumps every egui text style by one
/// point so labels, buttons and the status bar grow with the log rows.
pub fn install(ctx: &egui::Context) {
    let mut defs = FontDefinitions::default();
    defs.font_data.insert(
        MONO_CJK_KEY.to_owned(),
        Arc::new(FontData::from_static(MONO_CJK)),
    );
    defs.families
        .entry(FontFamily::Monospace)
        .or_default()
        .insert(0, MONO_CJK_KEY.to_owned());

    let proportional = defs.families.entry(FontFamily::Proportional).or_default();
    // Bundled monospace first, so the UI still has CJK/monospace coverage when
    // no system face is found; the system face (if any) goes in front of it.
    proportional.insert(0, MONO_CJK_KEY.to_owned());
    if let Some((_, index, bytes)) =
        first_readable(&system_ui_candidates(), |p| std::fs::read(p).ok())
    {
        defs.font_data.insert(
            SYSTEM_UI_KEY.to_owned(),
            Arc::new(FontData::from_blob(Arc::new(bytes), index)),
        );
        proportional.insert(0, SYSTEM_UI_KEY.to_owned());
    }

    ctx.set_fonts(defs);

    // Body 13 → 14, Small 9 → 10, Heading 18 → 19, Monospace/Button 13 → 14.
    for theme in [egui::Theme::Dark, egui::Theme::Light] {
        ctx.style_mut_of(theme, |s| {
            for id in s.text_styles.values_mut() {
                id.size += 1.0;
            }
        });
    }
}

/// System proportional UI fonts to try, best first: `(file, face index)`.
/// `.ttc` collections carry several faces; index 0 is the regular weight.
pub fn system_ui_candidates() -> Vec<(PathBuf, u32)> {
    let paths: &[(&str, u32)] = if cfg!(target_os = "windows") {
        &[
            (r"C:\Windows\Fonts\msyh.ttc", 0),  // Microsoft YaHei
            (r"C:\Windows\Fonts\msyhl.ttc", 0), // ... Light
            (r"C:\Windows\Fonts\simhei.ttf", 0),
        ]
    } else if cfg!(target_os = "macos") {
        &[
            ("/System/Library/Fonts/PingFang.ttc", 0),
            ("/System/Library/Fonts/STHeiti Light.ttc", 0),
        ]
    } else {
        &[
            (
                "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
                0,
            ),
            (
                "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
                0,
            ),
        ]
    };
    paths
        .iter()
        .map(|(p, i)| (PathBuf::from(p), *i))
        .collect()
}

/// First candidate whose file `read` returns bytes for. A missing file, a
/// permission error or a broken collection is simply skipped: the caller falls
/// back to the bundled face.
pub fn first_readable<F>(
    candidates: &[(PathBuf, u32)],
    mut read: F,
) -> Option<(PathBuf, u32, Vec<u8>)>
where
    F: FnMut(&Path) -> Option<Vec<u8>>,
{
    candidates
        .iter()
        .find_map(|(path, index)| read(path).map(|bytes| (path.clone(), *index, bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> egui::Context {
        let ctx = egui::Context::default();
        install(&ctx);
        ctx
    }

    fn cand(name: &str, index: u32) -> (PathBuf, u32) {
        (PathBuf::from(name), index)
    }

    #[test]
    fn font_is_a_cff_opentype_file() {
        // "OTTO": CFF outlines. This is what egui's skrifa-based stack reads.
        assert_eq!(&MONO_CJK[..4], b"OTTO");
        assert!(MONO_CJK.len() > 1 << 20, "font looks truncated");
    }

    #[test]
    fn cjk_cyrillic_latin_all_have_glyphs() {
        let ctx = ctx();
        for family in [FontFamily::Monospace, FontFamily::Proportional] {
            let id = egui::FontId::new(LOG_FONT_SIZE, family.clone());
            let ok = ctx
                .fonts_mut(|f| f.has_glyphs(&id, "LogSight 中文日志 ひらがな 한글 Кириллица"));
            assert!(ok, "{family:?} is missing a glyph from the sample line");
        }
    }

    #[test]
    fn cjk_advance_is_two_latin_cells() {
        // Monospace alignment: full-width CJK must be exactly two half-width cells.
        let ctx = ctx();
        let id = egui::FontId::monospace(LOG_FONT_SIZE);
        let (latin, cjk) = ctx
            .fonts_mut(|f| (f.glyph_width(&id, 'a'), f.glyph_width(&id, '中')));
        assert!(latin > 0.0 && cjk > 0.0);
        assert!((cjk / latin - 2.0).abs() < 0.05, "latin {latin} cjk {cjk}");
    }

    #[test]
    fn row_height_follows_the_font_size() {
        let ctx = ctx();
        let (small, large) = ctx.fonts_mut(|f| {
            (
                f.row_height(&egui::FontId::monospace(LOG_FONT_SIZE)),
                f.row_height(&egui::FontId::monospace(LOG_FONT_SIZE * 2.0)),
            )
        });
        assert!(large > small * 1.8, "small {small} large {large}");
    }

    #[test]
    fn falls_through_to_the_next_candidate() {
        // First path is not readable, second is: the second must be used.
        let list = [cand("missing.ttc", 0), cand("present.ttc", 1)];
        let got = first_readable(&list, |p| {
            (p == Path::new("present.ttc")).then(|| b"font".to_vec())
        })
        .expect("second candidate should be used");
        assert_eq!(got.0, Path::new("present.ttc"));
        assert_eq!(got.1, 1, "face index must be carried through");
        assert_eq!(got.2, b"font");
    }

    #[test]
    fn no_readable_candidate_is_none() {
        let list = [cand("missing.ttc", 0), cand("gone.ttc", 0)];
        assert!(first_readable(&list, |_| None).is_none());
        assert!(first_readable(&[], |_| Some(Vec::new())).is_none());
    }
}
