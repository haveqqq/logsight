//! `logsight.toml`: highlight rules (read by `highlight`) plus the settings
//! this module owns. Both live in one file so a user has one place to look.
//!
//! Only `language` is written back, and it is rewritten in place (one prepended
//! line) so rule comments and formatting survive a settings change.

use std::io;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::i18n;

#[derive(Debug, Default, Deserialize)]
struct File {
    #[serde(default)]
    language: Option<String>,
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
    path.and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|text| toml::from_str::<File>(&text).ok())
        .and_then(|f| f.language)
        .filter(|l| !l.trim().is_empty())
        .unwrap_or_else(|| i18n::AUTO.to_string())
}

/// Write `language = "..."` as a top-level key, keeping every other line.
pub fn save_language(path: &Path, language: &str) -> io::Result<()> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let mut out = String::with_capacity(text.len() + 32);
    out.push_str(&format!("language = \"{}\"\n", language.replace('"', "")));
    for line in text.lines() {
        if is_language_line(line) {
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    std::fs::write(path, out)
}

/// `language = ...` at the start of a line (top level), not `# language =`.
fn is_language_line(line: &str) -> bool {
    let t = line.trim_start();
    match t.strip_prefix("language") {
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
        assert_eq!(load_language(Some(Path::new("no-such-file.toml"))), i18n::AUTO);
        assert_eq!(load_language(None), i18n::AUTO);
    }

    #[test]
    fn reads_language_next_to_rules() {
        let p = tmp("cfg-read.toml");
        std::fs::write(&p, "language = \"zh-CN\"\n\n[[rules]]\nname = \"x\"\npattern = \"y\"\n").unwrap();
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
        assert!(!is_language_line("# language = \"en\""));
        assert!(is_language_line("language = \"auto\""));
        assert!(is_language_line("  language = \"en\""));
    }
}