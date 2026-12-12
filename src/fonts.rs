//! Embedded fonts.
//!
//! Noto Sans Mono CJK SC (OFL 1.1) is the single face for both families: it is
//! monospaced for Latin/Cyrillic and full-width for CJK, so log columns stay
//! aligned whichever script a line uses. The egui defaults stay behind it as
//! fallbacks (symbols, emoji, and anything this face happens not to cover).
//!
//! Licence and known gaps: `assets/fonts/LICENSE`, README "Known limitations".

use egui::{FontData, FontDefinitions, FontFamily};

/// Noto Sans Mono CJK SC Regular (OFL 1.1), see `assets/fonts/LICENSE`.
pub const MONO_CJK: &[u8] = include_bytes!("../assets/fonts/NotoSansMonoCJKsc-Regular.otf");
const MONO_CJK_KEY: &str = "noto-sans-mono-cjk-sc";

/// Register the bundled font as the primary face of both families.
pub fn install(ctx: &egui::Context) {
    let mut defs = FontDefinitions::default();
    defs.font_data.insert(
        MONO_CJK_KEY.to_owned(),
        std::sync::Arc::new(FontData::from_static(MONO_CJK)),
    );
    for family in [FontFamily::Monospace, FontFamily::Proportional] {
        defs.families
            .entry(family)
            .or_default()
            .insert(0, MONO_CJK_KEY.to_owned());
    }
    ctx.set_fonts(defs);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> egui::Context {
        let ctx = egui::Context::default();
        install(&ctx);
        ctx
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
            let id = egui::FontId::new(13.0, family.clone());
            let ok = ctx
                .fonts_mut(|f| f.has_glyphs(&id, "LogSight 中文日志 ひらがな 한글 Кириллица"));
            assert!(ok, "{family:?} is missing a glyph from the sample line");
        }
    }

    #[test]
    fn cjk_advance_is_two_latin_cells() {
        // Monospace alignment: full-width CJK must be exactly two half-width cells.
        let ctx = ctx();
        let id = egui::FontId::monospace(13.0);
        let (latin, cjk) = ctx.fonts_mut(|f| {
            (
                f.glyph_width(&id, 'a'),
                f.glyph_width(&id, '中'),
            )
        });
        assert!(latin > 0.0 && cjk > 0.0);
        assert!((cjk / latin - 2.0).abs() < 0.05, "latin {latin} cjk {cjk}");
    }
}
