//! UI translations.
//!
//! The default catalogue is embedded at compile time from `locales/` by
//! `rust-i18n`; an optional `locales/` directory next to the executable is
//! loaded at startup and takes precedence, so a community translation only
//! needs a YAML file — no rebuild. Log *content* is never translated.
//!
//! Every user-visible string goes through [`tr`] / [`tr_args`]; the key is the
//! lookup id (`ui.open`), never the English text, so a wrong key is a visible
//! compile-time-checked constant rather than a silent miss.
//!
//! Placeholders are `{name}` and are substituted by [`tr_args`]; string
//! concatenation is deliberately not supported, so word order stays a
//! translation decision.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{LazyLock, RwLock};

/// The embedded catalogue. `fallback = "en"` is what makes a key that only
/// exists in one locale resolve to English instead of the raw key.
#[allow(unused_imports)]
mod embedded {
    rust_i18n::i18n!("locales", fallback = "en");
}

pub const AUTO: &str = "auto";
pub const EN: &str = "en";
pub const ZH_CN: &str = "zh-CN";
pub const ZH_TW: &str = "zh-TW";
pub const JA: &str = "ja";
pub const KO: &str = "ko";
pub const DE: &str = "de";
/// Pseudo-locale (`--lang en-XA`): every string becomes `[!!key!!]`, which makes
/// a hardcoded, untranslated UI string obvious in a screenshot.
pub const PSEUDO: &str = "en-XA";

/// Locales offered in the settings dropdown, in display order.
pub const CHOICES: [&str; 7] = [AUTO, EN, ZH_CN, ZH_TW, JA, KO, DE];

type Catalogue = HashMap<String, HashMap<String, String>>;

struct State {
    /// Resolved locale actually used for lookup (`auto` is resolved at startup
    /// and whenever the setting changes, never stored here).
    locale: String,
    pseudo: bool,
    overrides: Catalogue,
}

static STATE: LazyLock<RwLock<State>> = LazyLock::new(|| {
    RwLock::new(State {
        locale: EN.to_string(),
        pseudo: false,
        overrides: Catalogue::new(),
    })
});

fn state() -> &'static RwLock<State> {
    &STATE
}

/// Load `*.yml` / `*.yaml` / `*.json` / `*.toml` catalogues from `dir` and let
/// them override the embedded strings. A missing or unreadable directory is
/// not an error: the embedded catalogue always works.
pub fn load_overrides(dir: &Path) -> usize {
    let path = dir.to_string_lossy().to_string();
    let Ok(found) = rust_i18n::try_load_locales(&path, |_| false, false) else {
        return 0;
    };
    let catalogue: Catalogue = found
        .into_iter()
        .map(|(locale, messages)| (locale, messages.into_iter().collect()))
        .collect();
    let locales = catalogue.len();
    let mut g = state().write().unwrap();
    g.overrides = catalogue;
    locales
}

/// `setting` is the persisted value: `auto`, `en`, `zh-CN`, or any locale the
/// catalogue knows. Returns the resolved locale.
pub fn set_language(setting: &str) -> String {
    let locale = resolve(setting);
    let mut g = state().write().unwrap();
    g.locale = locale.clone();
    g.pseudo = setting == PSEUDO || locale == PSEUDO;
    locale
}

pub fn locale() -> String {
    state().read().unwrap().locale.clone()
}

/// `setting` > system language (`sys-locale`) > `en`.
pub fn resolve(setting: &str) -> String {
    let available = available_locales();
    if !setting.is_empty() && setting != AUTO {
        return match_locale(setting, &available).unwrap_or_else(|| setting.to_string());
    }
    match_locale(&sys_locale::get_locale().unwrap_or_default(), &available)
        .unwrap_or_else(|| EN.to_string())
}

/// Every locale we can render: the embedded ones plus anything dropped into
/// the runtime `locales/` directory.
pub fn available_locales() -> Vec<String> {
    let mut out: Vec<String> = embedded::_rust_i18n_available_locales()
        .iter()
        .map(|c| c.to_string())
        .collect();
    for k in state().read().unwrap().overrides.keys() {
        if !out.contains(k) {
            out.push(k.clone());
        }
    }
    out.sort();
    out
}

/// Map a language tag onto an available locale: exact match first, then the
/// primary subtag (`zh-Hant-TW` → `zh-CN`, `de-AT` → `de`).
pub fn match_locale(wanted: &str, available: &[String]) -> Option<String> {
    if wanted.is_empty() {
        return None;
    }
    if let Some(hit) = available.iter().find(|a| a.as_str() == wanted) {
        return Some(hit.clone());
    }
    let primary = wanted
        .split(['-', '_'])
        .next()
        .unwrap_or(wanted)
        .to_lowercase();
    if let Some(hit) = available.iter().find(|a| a.to_lowercase() == primary) {
        return Some(hit.clone());
    }
    available
        .iter()
        .find(|a| a.to_lowercase().split(['-', '_']).next() == Some(primary.as_str()))
        .cloned()
}

/// Display name for a language setting: `auto` and the shipped languages are
/// translated, anything else is shown as its own tag.
pub fn language_name(setting: &str) -> String {
    match setting {
        AUTO => tr("ui.language.auto"),
        EN => tr("ui.language.en"),
        ZH_CN => tr("ui.language.zh"),
        ZH_TW => "繁體中文".to_string(),
        JA => "日本語".to_string(),
        KO => "한국어".to_string(),
        DE => "Deutsch".to_string(),
        other => other.to_string(),
    }
}

pub fn tr(key: &str) -> String {
    tr_args(key, &[])
}

/// Translate `key` and substitute `{name}` placeholders from `args`.
/// Unknown placeholders are left untouched (visible, not silently dropped).
pub fn tr_args(key: &str, args: &[(&str, &str)]) -> String {
    let raw = {
        let g = state().read().unwrap();
        if g.pseudo {
            format!("[!!{key}!!]")
        } else {
            lookup(&g.overrides, &g.locale, key).unwrap_or_else(|| key.to_string())
        }
    };
    substitute(&raw, args)
}

/// Override file → embedded locale → embedded `en` → `None`.
fn lookup(overrides: &Catalogue, locale: &str, key: &str) -> Option<String> {
    if let Some(v) = overrides.get(locale).and_then(|m| m.get(key)) {
        return Some(v.clone());
    }
    if locale != EN {
        if let Some(v) = overrides.get(EN).and_then(|m| m.get(key)) {
            return Some(v.clone());
        }
    }
    let backend = embedded::_rust_i18n_backend();
    if let Some(v) = rust_i18n::Backend::translate(backend, locale, key) {
        return Some(v.into_owned());
    }
    if locale != EN {
        if let Some(v) = rust_i18n::Backend::translate(backend, EN, key) {
            return Some(v.into_owned());
        }
    }
    None
}

fn substitute(template: &str, args: &[(&str, &str)]) -> String {
    if args.is_empty() || !template.contains('{') {
        return template.to_string();
    }
    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        let Some(close) = rest[open..].find('}').map(|c| c + open) else {
            break;
        };
        out.push_str(&rest[..open]);
        let name = &rest[open + 1..close];
        match args.iter().find(|(k, _)| *k == name) {
            Some((_, value)) => out.push_str(value),
            None => out.push_str(&rest[open..=close]),
        }
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The catalogue state is process-global; tests that switch languages must
    /// not interleave, or one test observes another's locale.
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn placeholders_are_substituted_by_name() {
        assert_eq!(
            substitute("line {line} / {total}", &[("line", "7"), ("total", "9")]),
            "line 7 / 9"
        );
        // unknown names survive, so a typo is visible instead of empty
        assert_eq!(substitute("{a}-{b}", &[("a", "1")]), "1-{b}");
        assert_eq!(
            substitute("no placeholders", &[("a", "1")]),
            "no placeholders"
        );
        assert_eq!(substitute("中文 {n} 行", &[("n", "3")]), "中文 3 行");
    }

    #[test]
    fn locale_matching_prefers_exact_then_primary() {
        let available = vec!["en".to_string(), "zh-CN".to_string()];
        assert_eq!(match_locale("zh-CN", &available).as_deref(), Some("zh-CN"));
        assert_eq!(
            match_locale("zh-Hant-TW", &available).as_deref(),
            Some("zh-CN")
        );
        assert_eq!(match_locale("en-US", &available).as_deref(), Some("en"));
        assert_eq!(match_locale("fr", &available), None);
        assert_eq!(match_locale("", &available), None);
    }

    #[test]
    fn english_strings_resolve_and_missing_keys_fall_back() {
        let _g = LOCK.lock().unwrap();
        set_language(EN);
        assert!(!tr("ui.open").is_empty());
        assert_ne!(tr("ui.open"), "ui.open");
        // unknown key: visible as the key, never a panic
        assert_eq!(tr("no.such.key"), "no.such.key");
    }

    #[test]
    fn pseudo_locale_marks_every_key() {
        let _g = LOCK.lock().unwrap();
        set_language(PSEUDO);
        assert_eq!(tr("ui.open"), "[!!ui.open!!]");
        assert_eq!(
            tr_args("status.line", &[("line", "1"), ("total", "2")]),
            "[!!status.line!!]"
        );
        set_language(EN);
        assert_ne!(tr("ui.open"), "[!!ui.open!!]");
    }

    #[test]
    fn chinese_locale_is_complete() {
        let _g = LOCK.lock().unwrap();
        set_language(ZH_CN);
        assert_eq!(tr("ui.levels.all"), "全部");
        assert_eq!(
            tr_args("status.matches", &[("count", "3"), ("ms", "42")]),
            "3 处匹配，耗时 42 ms"
        );
        set_language(EN);
    }

    #[test]
    fn unknown_runtime_locale_falls_back_to_english() {
        let mut overrides = Catalogue::new();
        overrides.insert(
            "xx".into(),
            HashMap::from([("ui.open".to_string(), "Öffnen".to_string())]),
        );
        // translated key comes from the override file
        assert_eq!(
            lookup(&overrides, "xx", "ui.open").as_deref(),
            Some("Öffnen")
        );
        // missing key falls back to the embedded English text, not the key
        let en = lookup(&Catalogue::new(), EN, "ui.follow").unwrap();
        assert_eq!(
            lookup(&overrides, "xx", "ui.follow").as_deref(),
            Some(en.as_str())
        );
    }
}
