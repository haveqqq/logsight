//! `logsight.toml`: highlight rules (read by `highlight`) plus the settings
//! this module owns. Both live in one file so a user has one place to look.
//!
//! Settings are written back in place (a few prepended lines) so rule comments
//! and formatting survive a change.

use std::io;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::i18n;

#[derive(Debug, Default, Deserialize)]
struct File {
    #[serde(default)]
    language: Option<String>,
    #[serde(default)]
    sidebar_open: Option<bool>,
    #[serde(default)]
    sidebar_tab: Option<String>,
    #[serde(default)]
    sidebar_width: Option<f32>,
}

/// Persisted right-sidebar state. `None` = never set, so the app decides.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Sidebar {
    pub open: Option<bool>,
    pub tab: Option<String>,
    pub width: Option<f32>,
}

/// `logsight.toml` next to the exe, then in the working directory.
pub fn find_existing() -> Option<PathBuf> {
    candidates().into_iter().find(|p| p.exists())
}

/// Where a setting change should be written: the file in use, else a new one
/// next to the exe.
pub fn settings_path() -> PathBuf {
    find_existing().unwrap_or_else(|| {
        candidates()
            .into_iter()
            .next()
            .unwrap_or_else(|| PathBuf::from("logsight.toml"))
    })
}

fn candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            out.push(dir.join("logsight.toml"));
        }
    }
    out.push(PathBuf::from("logsight.toml"));
    out
}

/// Persisted `language` setting; `auto` when absent or unreadable.
pub fn load_language(path: Option<&Path>) -> String {
    read(path)
        .and_then(|f| f.language)
        .filter(|l| !l.trim().is_empty())
        .unwrap_or_else(|| i18n::AUTO.to_string())
}

fn read(path: Option<&Path>) -> Option<File> {
    path.and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|text| toml::from_str::<File>(&text).ok())
}

/// Persisted sidebar state; missing keys stay `None`.
pub fn load_sidebar(path: Option<&Path>) -> Sidebar {
    let Some(f) = read(path) else {
        return Sidebar::default();
    };
    Sidebar {
        open: f.sidebar_open,
        tab: f.sidebar_tab,
        width: f.sidebar_width,
    }
}

/// Write `language = "..."` as a top-level key, keeping every other line.
pub fn save_language(path: &Path, language: &str) -> io::Result<()> {
    write_settings(
        path,
        &[("language", format!("\"{}\"", language.replace('"', "")))],
    )
}

/// Write the three `sidebar_*` keys, keeping every other line.
pub fn save_sidebar(path: &Path, sidebar: &Sidebar) -> io::Result<()> {
    let mut pairs: Vec<(&str, String)> = Vec::new();
    if let Some(open) = sidebar.open {
        pairs.push(("sidebar_open", open.to_string()));
    }
    if let Some(tab) = &sidebar.tab {
        pairs.push(("sidebar_tab", format!("\"{}\"", tab.replace('"', ""))));
    }
    if let Some(width) = sidebar.width {
        // Always a float: TOML reads `320` as an integer and the `f32` field
        // would then refuse it.
        pairs.push(("sidebar_width", format!("{:.1}", width)));
    }
    write_settings(path, &pairs)
}

/// Replace the given top-level keys with their new value, keeping the rest of
/// the file (rules, comments, blank lines) exactly as it was.
fn write_settings(path: &Path, pairs: &[(&str, String)]) -> io::Result<()> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let mut out = String::with_capacity(text.len() + 64 * pairs.len());
    for (key, value) in pairs {
        out.push_str(&format!("{key} = {value}\n"));
    }
    for line in text.lines() {
        if pairs.iter().any(|(key, _)| is_key_line(line, key)) {
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    std::fs::write(path, out)
}

/// `key = ...` at the start of a line (top level), not `# key =`.
fn is_key_line(line: &str, key: &str) -> bool {
    let t = line.trim_start();
    match t.strip_prefix(key) {
        Some(rest) => rest.trim_start().starts_with('='),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join("logsight-tests");
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }

    #[test]
    fn missing_file_means_auto() {
        assert_eq!(
            load_language(Some(Path::new("no-such-file.toml"))),
            i18n::AUTO
        );
        assert_eq!(load_language(None), i18n::AUTO);
    }

    #[test]
    fn reads_language_next_to_rules() {
        let p = tmp("cfg-read.toml");
        std::fs::write(
            &p,
            "language = \"zh-CN\"\n\n[[rules]]\nname = \"x\"\npattern = \"y\"\n",
        )
        .unwrap();
        assert_eq!(load_language(Some(&p)), "zh-CN");
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn save_keeps_rules_and_replaces_old_value() {
        let p = tmp("cfg-save.toml");
        std::fs::write(
            &p,
            "# my rules\nlanguage = \"en\"\n\n[[rules]]\nname = \"n\"\npattern = '\\\\bX\\\\b'\n",
        )
        .unwrap();
        save_language(&p, "zh-CN").unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        assert_eq!(text.matches("language = ").count(), 1);
        assert!(text.starts_with("language = \"zh-CN\"\n"));
        assert!(text.contains("# my rules"));
        assert!(text.contains("pattern = '\\\\bX\\\\b'"));
        assert_eq!(load_language(Some(&p)), "zh-CN");
        // the rules still parse
        let rs = crate::highlight::RuleSet::load(Some(&p));
        assert!(rs.error.is_none(), "{:?}", rs.error);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn comments_are_not_mistaken_for_the_setting() {
        assert!(!is_key_line("# language = \"en\"", "language"));
        assert!(is_key_line("language = \"auto\"", "language"));
        assert!(is_key_line("  language = \"en\"", "language"));
        // A prefix key never swallows the longer one, or vice versa.
        assert!(!is_key_line("sidebar_open = true", "sidebar"));
        assert!(!is_key_line("sidebar = true", "sidebar_open"));
        assert!(is_key_line("sidebar_open = true", "sidebar_open"));
    }

    #[test]
    fn sidebar_state_round_trips_and_keeps_the_other_settings() {
        let p = tmp("cfg-sidebar.toml");
        std::fs::write(
            &p,
            "language = \"zh-CN\"\n\n[[rules]]\nname = \"n\"\npattern = 'ERROR'\n",
        )
        .unwrap();
        let none = load_sidebar(Some(&p));
        assert_eq!(none, Sidebar::default(), "nothing saved yet");

        let saved = Sidebar {
            open: Some(true),
            tab: Some("detail".into()),
            width: Some(360.0),
        };
        save_sidebar(&p, &saved).unwrap();
        assert_eq!(load_sidebar(Some(&p)), saved);
        // The language and the rules survive a sidebar save.
        assert_eq!(load_language(Some(&p)), "zh-CN");
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains("[[rules]]"));
        assert!(text.contains("sidebar_width = 360.0"));
        let rs = crate::highlight::RuleSet::load(Some(&p));
        assert!(rs.error.is_none(), "{:?}", rs.error);

        // Saving again replaces the values instead of appending another copy.
        let flipped = Sidebar {
            open: Some(false),
            tab: Some("map".into()),
            width: Some(240.0),
        };
        save_sidebar(&p, &flipped).unwrap();
        save_sidebar(&p, &flipped).unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        assert_eq!(text.matches("sidebar_open = ").count(), 1);
        assert_eq!(text.matches("sidebar_tab = ").count(), 1);
        assert_eq!(text.matches("sidebar_width = ").count(), 1);
        assert_eq!(load_sidebar(Some(&p)), flipped);
        let _ = std::fs::remove_file(&p);
    }
}
