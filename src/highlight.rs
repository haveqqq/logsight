//! Highlight rule engine: built-in log rules plus `logsight.toml` overrides.
//!
//! Rules are plain regular expressions over the *decoded* text of a line, so
//! they only ever run on visible lines (a few dozen per frame) and only once
//! per line thanks to the galley cache in `render`.

use std::path::{Path, PathBuf};

use egui::Color32;
use regex::Regex;
use serde::Deserialize;

const MAX_RULES: usize = 64;
const MAX_SPANS_PER_RULE: usize = 256;

#[derive(Clone, Debug)]
pub struct Rule {
    pub name: String,
    pub pattern: String,
    pub color: Option<Color32>,
    pub bold: bool,
    pub italic: bool,
    pub background: Option<Color32>,
    pub builtin: bool,
}

pub struct CompiledRule {
    pub rule: Rule,
    pub re: Regex,
}

/// A styled run of bytes inside one line; `rule` indexes `RuleSet::rules`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    pub start: usize,
    pub end: usize,
    pub rule: Option<u16>,
}

pub struct RuleSet {
    pub rules: Vec<CompiledRule>,
    /// Visible, non-fatal problem (bad TOML, bad regex, bad colour...).
    pub error: Option<String>,
    pub loaded_from: Option<PathBuf>,
    pub revision: u64,
}

#[derive(Debug, Default, Deserialize)]
struct ConfigFile {
    #[serde(default)]
    rules: Vec<ConfigRule>,
}

#[derive(Debug, Deserialize)]
struct ConfigRule {
    name: String,
    pattern: String,
    #[serde(default)]
    color: Option<String>,
    #[serde(default)]
    bold: bool,
    #[serde(default)]
    italic: bool,
    #[serde(default)]
    background: Option<String>,
    #[serde(default = "yes")]
    enabled: bool,
}

fn yes() -> bool {
    true
}

fn hex(s: &str) -> Option<Color32> {
    let s = s.trim().trim_start_matches('#');
    let v = u32::from_str_radix(s, 16).ok()?;
    match s.len() {
        6 => Some(Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)),
        3 => Some(Color32::from_rgb(
            ((v >> 8) & 0xF) as u8 * 17,
            ((v >> 4) & 0xF) as u8 * 17,
            (v & 0xF) as u8 * 17,
        )),
        8 => Some(Color32::from_rgba_premultiplied(
            (v >> 24) as u8,
            (v >> 16) as u8,
            (v >> 8) as u8,
            v as u8,
        )),
        _ => None,
    }
}

/// Built-in rules. Order matters: earlier rules win on overlapping bytes.
fn builtin_rules() -> Vec<Rule> {
    let r = |name: &str, pattern: &str, color: &str, bold: bool| Rule {
        name: name.into(),
        pattern: pattern.into(),
        color: hex(color),
        bold,
        italic: false,
        background: None,
        builtin: true,
    };
    vec![
        // timestamps first: they must not be eaten by the number rule
        r(
            "timestamp-iso",
            r"\b\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}:\d{2}(?:[.,]\d{3,9})?(?:Z|[+-]\d{2}:?\d{2})?\b",
            "#7f8c99",
            false,
        ),
        r(
            "timestamp-syslog",
            r"^[A-Z][a-z]{2} [ 0-9]\d \d{2}:\d{2}:\d{2}",
            "#7f8c99",
            false,
        ),
        r(
            "timestamp-bracketed",
            r"\[\d{2}:\d{2}:\d{2}(?:[.,]\d{3,9})?\]",
            "#7f8c99",
            false,
        ),
        // levels
        r(
            "level-error",
            r"\b(?:ERROR|FATAL|CRITICAL|SEVERE|EMERG|ALERT)\b",
            "#ff6b81",
            true,
        ),
        r("level-warn", r"\b(?:WARN|WARNING)\b", "#ffd166", true),
        r("level-info", r"\b(?:INFO|NOTICE)\b", "#56b6c2", false),
        r("level-debug", r"\bDEBUG\b", "#6b7a8f", false),
        r("level-trace", r"\b(?:TRACE|VERBOSE)\b", "#55606e", false),
        // JSON
        r("json-key", r#""(?:[^"\\]|\\.)*"\s*:"#, "#7fd1ff", false),
        r("json-string", r#""(?:[^"\\]|\\.)*""#, "#98c379", false),
        r(
            "number",
            r"\b-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?\b",
            "#d19a66",
            false,
        ),
        r(
            "uuid",
            r"\b[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}\b",
            "#c678dd",
            false,
        ),
        r(
            "ip",
            r"\b\d{1,3}(?:\.\d{1,3}){3}(?::\d{1,5})?\b",
            "#4ec9b0",
            false,
        ),
        // java / python / syslog-ish structure
        r(
            "java-thread",
            r"\[(?:main|Thread-\d+|[a-z]+-nio[^\]\s]*|pool-\d+-thread-\d+|[A-Za-z0-9_.-]+-exec-\d+)\]",
            "#8ab4f8",
            false,
        ),
        r(
            "java-logger",
            r"\b(?:[a-z][\w]*\.){2,}[A-Z][\w$]*\b",
            "#a9b7c6",
            false,
        ),
        r(
            "python-frame",
            r#"File "[^"]+", line \d+"#,
            "#8ab4f8",
            false,
        ),
        r(
            "exception",
            r"\b(?:Exception|Error|panic|panicked)\b",
            "#ff6b81",
            false,
        ),
        r("single-quoted", r"'[^']{1,200}'", "#98c379", false),
    ]
}

impl RuleSet {
    pub fn builtin() -> RuleSet {
        let mut problems = Vec::new();
        let rules = compile(builtin_rules(), &mut problems);
        RuleSet {
            rules,
            error: (!problems.is_empty()).then(|| problems.join("; ")),
            loaded_from: None,
            revision: 1,
        }
    }

    /// Built-in rules plus the TOML file, if any. Parse problems are reported
    /// in `error` instead of panicking; the built-ins always stay available.
    pub fn load(path: Option<&Path>) -> RuleSet {
        let mut set = RuleSet::builtin();
        let Some(path) = path else { return set };
        if !path.exists() {
            set.error = Some(format!("rules file not found: {}", path.display()));
            return set;
        }
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) => {
                set.error = Some(format!("cannot read {}: {e}", path.display()));
                return set;
            }
        };
        let cfg: ConfigFile = match toml::from_str(&text) {
            Ok(c) => c,
            Err(e) => {
                set.error = Some(format!("{}: {e}", path.display()));
                return set;
            }
        };
        let mut rules: Vec<Rule> = Vec::new();
        let mut problems: Vec<String> = Vec::new();
        for (i, cr) in cfg.rules.into_iter().enumerate() {
            if !cr.enabled {
                continue;
            }
            let color = match cr.color.as_deref() {
                Some(h) => match hex(h) {
                    Some(c) => Some(c),
                    None => {
                        problems.push(format!("rule {i} ({}) bad color {h:?}", cr.name));
                        None
                    }
                },
                None => None,
            };
            let background = cr.background.as_deref().and_then(hex);
            rules.push(Rule {
                name: cr.name,
                pattern: cr.pattern,
                color,
                bold: cr.bold,
                italic: cr.italic,
                background,
                builtin: false,
            });
        }
        // user rules are prepended so they win over built-ins
        let mut all = rules;
        all.extend(builtin_rules());
        set.rules = compile(all, &mut problems);
        set.revision += 1;
        set.loaded_from = Some(path.to_path_buf());
        set.error = (!problems.is_empty()).then(|| problems.join("; "));
        set
    }

    pub fn style_of(&self, rule: Option<u16>) -> Option<&Rule> {
        rule.and_then(|i| self.rules.get(i as usize))
            .map(|c| &c.rule)
    }

    /// Non-overlapping styled runs for one line of text (byte ranges).
    pub fn runs(&self, text: &str) -> Vec<Run> {
        if text.is_empty() || self.rules.is_empty() {
            return vec![Run {
                start: 0,
                end: text.len(),
                rule: None,
            }];
        }
        let mut owner: Vec<u16> = vec![u16::MAX; text.len()];
        let mut hits = 0usize;
        for (ri, cr) in self.rules.iter().enumerate() {
            if ri >= u16::MAX as usize {
                break;
            }
            let mut n = 0;
            for m in cr.re.find_iter(text) {
                if m.start() >= m.end() {
                    continue;
                }
                let touched = owner[m.start()..m.end()].iter().any(|o| *o == u16::MAX);
                if !touched {
                    continue;
                }
                for o in &mut owner[m.start()..m.end()] {
                    if *o == u16::MAX {
                        *o = ri as u16;
                    }
                }
                hits += 1;
                n += 1;
                if n >= MAX_SPANS_PER_RULE {
                    break;
                }
            }
            if hits >= MAX_SPANS_PER_RULE * 4 {
                break;
            }
        }
        let mut runs: Vec<Run> = Vec::new();
        let mut i = 0usize;
        while i < owner.len() {
            let cur = owner[i];
            let mut j = i + 1;
            while j < owner.len() && owner[j] == cur {
                j += 1;
            }
            runs.push(Run {
                start: i,
                end: j,
                rule: if cur == u16::MAX { None } else { Some(cur) },
            });
            i = j;
        }
        runs
    }

    pub fn names(&self) -> Vec<&str> {
        self.rules.iter().map(|c| c.rule.name.as_str()).collect()
    }
}

/// Compile rules, collecting problems instead of failing: a broken rule must
/// never take the viewer down, but the user has to be able to see why a rule
/// did not apply.
fn compile(rules: Vec<Rule>, problems: &mut Vec<String>) -> Vec<CompiledRule> {
    let mut out = Vec::new();
    for rule in rules.into_iter().take(MAX_RULES) {
        match Regex::new(&rule.pattern) {
            Ok(re) => out.push(CompiledRule { rule, re }),
            Err(e) => problems.push(format!("rule {:?}: {e}", rule.name)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_marks_level_and_json() {
        let rs = RuleSet::builtin();
        let text = r#"2024-05-12T08:31:07Z ERROR {"id":"A1","n":42}"#;
        let runs = rs.runs(text);
        let styled: Vec<(usize, &str)> = runs
            .iter()
            .filter_map(|r| r.rule.map(|i| (i as usize, &text[r.start..r.end])))
            .collect();
        assert!(styled.iter().any(
            |(i, s)| rs.rules[*i].rule.name == "timestamp-iso" && *s == "2024-05-12T08:31:07Z"
        ));
        assert!(styled
            .iter()
            .any(|(i, s)| rs.rules[*i].rule.name == "level-error" && *s == "ERROR"));
        assert!(styled
            .iter()
            .any(|(i, _)| rs.rules[*i].rule.name == "json-key"));
        assert!(styled
            .iter()
            .any(|(i, s)| rs.rules[*i].rule.name == "number" && *s == "42"));
    }

    #[test]
    fn runs_cover_whole_line_without_overlap() {
        let rs = RuleSet::builtin();
        let text = "INFO 12:00:00 value=17.5";
        let runs = rs.runs(text);
        assert_eq!(runs.first().unwrap().start, 0);
        assert_eq!(runs.last().unwrap().end, text.len());
        for w in runs.windows(2) {
            assert_eq!(w[0].end, w[1].start);
        }
    }

    #[test]
    fn config_errors_are_visible_not_fatal() {
        let dir = std::env::temp_dir().join("logsight-tests");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("bad.toml");
        std::fs::write(&p, "[[rules]\nname = oops").unwrap();
        let rs = RuleSet::load(Some(&p));
        assert!(rs.error.is_some());
        assert!(!rs.rules.is_empty(), "built-ins must survive");
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn custom_rule_wins_over_builtin() {
        let dir = std::env::temp_dir().join("logsight-tests");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("custom.toml");
        std::fs::write(
            &p,
            r##"
[[rules]]
name = "level"
pattern = '\b(ERROR|FATAL)\b'
color = "#ff6b81"
bold = true
"##,
        )
        .unwrap();
        let rs = RuleSet::load(Some(&p));
        assert!(rs.error.is_none(), "{:?}", rs.error);
        let runs = rs.runs("ERROR here");
        let first = runs.iter().find(|r| r.rule.is_some()).unwrap();
        assert_eq!(rs.rules[first.rule.unwrap() as usize].rule.name, "level");
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn hex_colors() {
        assert_eq!(hex("#ff6b81"), Some(Color32::from_rgb(255, 107, 129)));
        assert_eq!(hex("fff"), Some(Color32::from_rgb(255, 255, 255)));
        assert_eq!(hex("zzz"), None);
    }
}
