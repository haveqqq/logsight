//! Translation catalogue contract: en and zh-CN must stay in lockstep, and a
//! missing translation must fall back to English instead of showing the key.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Mutex;

use logsight::i18n;

/// The i18n state is global, so tests that switch locale must not interleave.
static LOCK: Mutex<()> = Mutex::new(());

type Catalog = BTreeMap<String, BTreeMap<String, String>>;

fn load(dir: &str) -> Catalog {
    rust_i18n::try_load_locales(dir, |_| false, true)
        .unwrap_or_else(|e| panic!("cannot load {dir}: {e}"))
}

fn shipped() -> Catalog {
    load(concat!(env!("CARGO_MANIFEST_DIR"), "/locales"))
}

fn placeholders(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let Some(close) = rest[open..].find('}').map(|c| c + open) else {
            break;
        };
        out.insert(rest[open + 1..close].to_string());
        rest = &rest[close + 1..];
    }
    out
}

#[test]
fn all_shipped_locales_exist() {
    let c = shipped();
    for tag in ["en", "zh-CN", "zh-TW", "ja", "ko", "de"] {
        assert!(c.contains_key(tag), "locales/{tag}.yml is missing");
    }
}

#[test]
fn key_sets_are_identical() {
    let c = shipped();
    let en = &c["en"];
    let en_keys: BTreeSet<&String> = en.keys().collect();
    for (locale, messages) in &c {
        let keys: BTreeSet<&String> = messages.keys().collect();
        let missing: Vec<_> = en_keys.difference(&keys).collect();
        let extra: Vec<_> = keys.difference(&en_keys).collect();
        assert!(
            missing.is_empty(),
            "{locale} is missing {} key(s): {missing:?}",
            missing.len()
        );
        assert!(
            extra.is_empty(),
            "{locale} has {} key(s) that en does not: {extra:?}",
            extra.len()
        );
    }
    assert!(!en_keys.is_empty());
}

#[test]
fn placeholder_sets_match_per_key() {
    let c = shipped();
    let en = &c["en"];
    for (locale, messages) in &c {
        for (key, value) in en {
            let want = placeholders(value);
            let got = placeholders(&messages[key]);
            assert_eq!(want, got, "{locale}: placeholder mismatch for {key:?}");
        }
    }
}

#[test]
fn no_translation_is_empty() {
    let c = shipped();
    for (locale, messages) in &c {
        for (key, value) in messages {
            assert!(!value.trim().is_empty(), "{locale}/{key} is empty");
        }
    }
}

#[test]
fn every_key_resolves_in_every_locale() {
    let _g = LOCK.lock().unwrap();
    let c = shipped();
    for locale in c.keys() {
        i18n::set_language(locale);
        for key in c["en"].keys() {
            let text = i18n::tr(key);
            assert_ne!(&text, key, "{locale}: key {key:?} fell through to itself");
            assert!(!text.is_empty(), "{locale}: {key:?} is empty");
        }
    }
    i18n::set_language(i18n::EN);
}

#[test]
fn pseudo_locale_marks_every_key() {
    let _g = LOCK.lock().unwrap();
    let c = shipped();
    i18n::set_language(i18n::PSEUDO);
    for key in c["en"].keys() {
        assert_eq!(i18n::tr(key), format!("[!!{key}!!]"), "key {key:?}");
    }
    i18n::set_language(i18n::EN);
}

#[test]
fn placeholders_are_filled_in_every_language() {
    let _g = LOCK.lock().unwrap();
    let locales = i18n::available_locales();
    for locale in &locales {
        i18n::set_language(locale);
        let text = i18n::tr_args("status.matches", &[("count", "1234"), ("ms", "56")]);
        assert!(text.contains("1234"), "{locale}: {text}");
        assert!(text.contains("56"), "{locale}: {text}");
        assert!(
            !text.contains('{'),
            "{locale}: unfilled placeholder in {text}"
        );
    }
    i18n::set_language(i18n::EN);
}

#[test]
fn unknown_keys_never_panic() {
    let _g = LOCK.lock().unwrap();
    i18n::set_language(i18n::ZH_CN);
    assert_eq!(i18n::tr("does.not.exist"), "does.not.exist");
    i18n::set_language(i18n::EN);
}

/// A community translation next to the exe: partial files must fall back to
/// English per key, not to the key itself.
#[test]
fn runtime_override_falls_back_to_english() {
    let _g = LOCK.lock().unwrap();
    let dir = std::env::temp_dir()
        .join("logsight-tests")
        .join("locales-xx");
    std::fs::create_dir_all(&dir).unwrap();
    write(&dir, "xx.yml", "_version: 1\nui.open: \"Öffnen\"\n");
    write(&dir, "en.yml", "_version: 1\nui.open: \"Open\"\n");

    assert_eq!(i18n::load_overrides(&dir), 2);
    i18n::set_language("xx");
    assert_eq!(i18n::tr("ui.open"), "Öffnen");
    // not translated in de.yml -> embedded English, not "ui.follow"
    assert_eq!(i18n::tr("ui.follow"), "follow");
    assert!(i18n::available_locales().contains(&"xx".to_string()));

    i18n::set_language(i18n::EN);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn language_resolution_follows_setting_then_system_then_english() {
    let available = i18n::available_locales();
    assert!(available.contains(&i18n::EN.to_string()));
    assert!(available.contains(&i18n::ZH_CN.to_string()));
    assert!(available.contains(&i18n::ZH_TW.to_string()));
    assert!(available.contains(&i18n::JA.to_string()));
    assert!(available.contains(&i18n::KO.to_string()));
    assert!(available.contains(&i18n::DE.to_string()));

    // explicit setting wins, including regional variants of a shipped language
    assert_eq!(i18n::resolve(i18n::ZH_CN), i18n::ZH_CN);
    assert_eq!(i18n::resolve("zh-Hant-HK"), i18n::ZH_CN);
    assert_eq!(i18n::resolve(i18n::EN), i18n::EN);

    // `auto` resolves to something we can actually render
    let auto = i18n::resolve(i18n::AUTO);
    assert!(
        available.contains(&auto),
        "auto resolved to {auto}, not in {available:?}"
    );
}

#[test]
fn settings_round_trip_through_the_toml_file() {
    let dir = std::env::temp_dir().join("logsight-tests");
    std::fs::create_dir_all(&dir).unwrap();
    let path: PathBuf = dir.join("i18n-settings.toml");
    let _ = std::fs::remove_file(&path);

    assert_eq!(logsight::config::load_language(Some(&path)), i18n::AUTO);
    logsight::config::save_language(&path, i18n::ZH_CN).unwrap();
    assert_eq!(logsight::config::load_language(Some(&path)), i18n::ZH_CN);

    // an existing rules file keeps its rules when the setting is written
    std::fs::write(
        &path,
        "language = \"en\"\n\n[[rules]]\nname = \"x\"\npattern = 'ERROR'\n",
    )
    .unwrap();
    logsight::config::save_language(&path, i18n::AUTO).unwrap();
    assert_eq!(logsight::config::load_language(Some(&path)), i18n::AUTO);
    let rules = logsight::highlight::RuleSet::load(Some(&path));
    assert!(rules.error.is_none(), "{:?}", rules.error);
    let _ = std::fs::remove_file(&path);
}

fn write(dir: &PathBuf, name: &str, body: &str) {
    std::fs::write(dir.join(name), body).unwrap();
}
