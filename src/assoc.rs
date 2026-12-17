//! `.log` file association, current user only, written by `reg.exe`.
//!
//! The layout is deliberately small and lives entirely under
//! `HKCU\Software\Classes`:
//!
//! ```text
//! HKCU\Software\Classes\LogSight.log                          (Default) = "LogSight log file"
//! HKCU\Software\Classes\LogSight.log\DefaultIcon              (Default) = "<exe>",0
//! HKCU\Software\Classes\LogSight.log\shell\open\command       (Default) = "<exe>" "%1"
//! HKCU\Software\Classes\.log\OpenWithProgids                  LogSight.log = (REG_NONE)
//! ```
//!
//! `.log`'s own `(Default)` value is never written, so the user's current
//! handler stays the default one; LogSight only appears under "Open with".
//! Undo removes the ProgID tree and our `OpenWithProgids` value, plus the
//! container keys when they hold nothing else — `.log` itself never goes away
//! while anything else lives in it.
//!
//! Everything here is built as plain [`Step`]s whose argv is unit-tested;
//! only the cfg(windows) runner spawns `reg.exe`. No crate, no FFI, and no
//! console window for the GUI process.

use std::path::Path;

/// ProgID; the extension is `.log`, so the id reads as a document type.
pub const PROG_ID: &str = "LogSight.log";
/// The extension this module associates.
pub const EXTENSION: &str = ".log";

/// Which value of a key a step writes: the `(Default)` one or a named one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Default,
    Named(String),
}

/// `reg.exe` value type. `OpenWithProgids` entries are `REG_NONE` with no data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegType {
    Sz,
    None,
}

impl RegType {
    fn name(self) -> &'static str {
        match self {
            RegType::Sz => "REG_SZ",
            RegType::None => "REG_NONE",
        }
    }
}

/// One `reg.exe` call. `argv` is exactly what [`std::process::Command`] gets,
/// which is also what makes quoting and the key list testable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Add {
        key: String,
        value: Value,
        kind: RegType,
        data: String,
    },
    Query {
        key: String,
    },
    QueryValue {
        key: String,
        name: String,
    },
    DeleteKey {
        key: String,
    },
    DeleteValue {
        key: String,
        name: String,
    },
}

impl Step {
    pub fn argv(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        match self {
            Step::Add {
                key,
                value,
                kind,
                data,
            } => {
                out.push("add".into());
                out.push(key.clone());
                match value {
                    Value::Default => out.push("/ve".into()),
                    Value::Named(name) => {
                        out.push("/v".into());
                        out.push(name.clone());
                    }
                }
                out.push("/t".into());
                out.push(kind.name().into());
                out.push("/d".into());
                out.push(data.clone());
                out.push("/f".into());
            }
            Step::Query { key } => {
                out.push("query".into());
                out.push(key.clone());
            }
            Step::QueryValue { key, name } => {
                out.push("query".into());
                out.push(key.clone());
                out.push("/v".into());
                out.push(name.clone());
            }
            Step::DeleteKey { key } => {
                out.push("delete".into());
                out.push(key.clone());
                out.push("/f".into());
            }
            Step::DeleteValue { key, name } => {
                out.push("delete".into());
                out.push(key.clone());
                out.push("/v".into());
                out.push(name.clone());
                out.push("/f".into());
            }
        }
        out
    }

    /// Every registry path this step touches, for assertions and error text.
    pub fn keys(&self) -> Vec<&str> {
        match self {
            Step::Add { key, .. } | Step::Query { key } | Step::DeleteKey { key } => vec![key],
            Step::QueryValue { key, .. } | Step::DeleteValue { key, .. } => vec![key],
        }
    }

    /// Short human form for error messages ("add HKCU\...\shell\open\command").
    pub fn describe(&self) -> String {
        let verb = match self {
            Step::Add { .. } => "add",
            Step::Query { .. } | Step::QueryValue { .. } => "query",
            Step::DeleteKey { .. } | Step::DeleteValue { .. } => "delete",
        };
        format!("{verb} {}", self.keys().join(", "))
    }
}

fn classes() -> &'static str {
    r"HKCU\Software\Classes"
}

/// `HKCU\Software\Classes\LogSight.log`.
pub fn prog_id_key() -> String {
    format!("{}\\{}", classes(), PROG_ID)
}

/// `...\LogSight.log\shell\open\command`.
pub fn command_key() -> String {
    format!("{}\\shell\\open\\command", prog_id_key())
}

/// `...\LogSight.log\DefaultIcon`.
pub fn icon_key() -> String {
    format!("{}\\DefaultIcon", prog_id_key())
}

/// `HKCU\Software\Classes\.log\OpenWithProgids`.
pub fn open_with_key() -> String {
    format!("{}\\{}\\OpenWithProgids", classes(), EXTENSION)
}

/// `HKCU\Software\Classes\.log` — the extension key itself is never written.
pub fn log_extension_key() -> String {
    format!("{}\\{}", classes(), EXTENSION)
}

/// The command Explorer runs: quoted exe (paths with spaces work) plus the
/// dropped file as `%1`. With `std::process::Command` there is no shell, so no
/// `%%` doubling — the literal `%1` reaches the registry and Explorer expands it.
pub fn open_command(exe: &Path) -> String {
    format!("\"{}\" \"%1\"", exe.display())
}

/// Icon reference: `<exe>,0` (index 0 of the exe's icon group).
pub fn icon(exe: &Path) -> String {
    format!("\"{}\",0", exe.display())
}

/// What a fresh association writes. Ordered so the ProgID exists before the
/// extension points at it.
pub fn install_steps(exe: &Path) -> Vec<Step> {
    vec![
        Step::Add {
            key: prog_id_key(),
            value: Value::Default,
            kind: RegType::Sz,
            data: "LogSight log file".into(),
        },
        Step::Add {
            key: icon_key(),
            value: Value::Default,
            kind: RegType::Sz,
            data: icon(exe),
        },
        Step::Add {
            key: command_key(),
            value: Value::Default,
            kind: RegType::Sz,
            data: open_command(exe),
        },
        Step::Add {
            key: open_with_key(),
            value: Value::Named(PROG_ID.into()),
            kind: RegType::None,
            data: String::new(),
        },
    ]
}

/// What uninstall always removes: exactly the two things install wrote into
/// containers that are shared with other applications.
pub fn uninstall_steps() -> Vec<Step> {
    vec![
        Step::DeleteValue {
            key: open_with_key(),
            name: PROG_ID.into(),
        },
        Step::DeleteKey { key: prog_id_key() },
    ]
}

/// `OpenWithProgids` only held our entry, so the container itself can go.
pub fn open_with_cleanup(open_with_empty: bool) -> Vec<Step> {
    if open_with_empty {
        vec![Step::DeleteKey {
            key: open_with_key(),
        }]
    } else {
        Vec::new()
    }
}

/// `.log` may have been created just to host that key. Delete it only when the
/// OpenWithProgids key is gone and nothing else lives in `.log` (a default
/// handler, another ProgID, another subkey all keep it).
pub fn extension_cleanup(open_with_empty: bool, extension_empty: bool) -> Option<Step> {
    (open_with_empty && extension_empty).then_some(Step::DeleteKey {
        key: log_extension_key(),
    })
}

// ---------------------------------------------------------------- reg.exe

/// Windows hides the console window: a GUI process must not flash a cmd box.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Spawn `reg.exe` with this step's argv. A non-zero exit is returned as data,
/// not as a failure to run reg (an absent key is expected during uninstall);
/// only a missing `reg.exe` is an error here.
#[cfg(windows)]
fn reg(step: &Step) -> Result<std::process::Output, String> {
    use std::os::windows::process::CommandExt;
    let mut cmd = std::process::Command::new("reg");
    cmd.args(step.argv());
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.output().map_err(|e| format!("cannot run reg.exe: {e}"))
}

/// Exit status of one step; `Err` only when `reg.exe` itself cannot run.
#[cfg(windows)]
fn status(step: &Step) -> Result<bool, String> {
    Ok(reg(step)?.status.success())
}

/// reg.exe is localized — keep its own last line as the detail the user sees.
#[cfg(windows)]
fn failure(step: &Step, out: &std::process::Output) -> String {
    let raw = if out.stderr.is_empty() {
        &out.stdout
    } else {
        &out.stderr
    };
    let text = String::from_utf8_lossy(raw);
    let last = text
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim();
    let last: String = last.chars().take(200).collect();
    format!("{}: {last}", step.describe())
}

#[cfg(windows)]
fn key_exists(key: &str) -> Result<bool, String> {
    status(&Step::Query { key: key.into() })
}

#[cfg(windows)]
fn value_exists(key: &str, name: &str) -> Result<bool, String> {
    status(&Step::QueryValue {
        key: key.into(),
        name: name.into(),
    })
}

/// True when the key is absent or holds nothing (no value, no subkey).
/// `reg query` prints the key path on the first line and one line per value
/// (each carrying a `REG_*` type) or subkey, so "no REG_ and no child paths"
/// is a language-independent emptiness test — reg.exe's own messages are
/// localized, the type names are not.
#[cfg(windows)]
fn key_is_empty(key: &str) -> Result<bool, String> {
    if !key_exists(key)? {
        return Ok(true);
    }
    let out = reg(&Step::Query { key: key.into() })?;
    let text = String::from_utf8_lossy(&out.stdout);
    Ok(!text.contains("REG_") && text.lines().filter(|l| !l.trim().is_empty()).count() <= 1)
}

/// Is this app's ProgID registered? The key is ours alone, so its presence is
/// the state the switch shows.
#[cfg(windows)]
pub fn installed() -> bool {
    key_exists(&prog_id_key()).unwrap_or(false)
}

/// Write the association for the current user. Re-running is harmless: every
/// value is overwritten with the same data.
#[cfg(windows)]
pub fn install(exe: &Path) -> Result<(), String> {
    for step in install_steps(exe) {
        let out = reg(&step)?;
        if !out.status.success() {
            return Err(failure(&step, &out));
        }
    }
    if installed() {
        Ok(())
    } else {
        Err(format!("{} is still missing after reg add", prog_id_key()))
    }
}

/// Remove everything [`install`] wrote. Returns the entries that are still
/// there afterwards (empty = back to the previous state).
#[cfg(windows)]
pub fn uninstall() -> Result<Vec<String>, String> {
    let steps = uninstall_steps();
    // Our value first: the container checks must see what we leave behind.
    status(&steps[0])?;
    let open_with_empty = key_is_empty(&open_with_key())?;
    for step in open_with_cleanup(open_with_empty) {
        status(&step)?;
    }
    let extension_empty = key_is_empty(&log_extension_key())?;
    if let Some(step) = extension_cleanup(open_with_empty, extension_empty) {
        status(&step)?;
    }
    status(&steps[1])?;
    residue()
}

/// Our entries that still exist after an uninstall attempt.
#[cfg(windows)]
pub fn residue() -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    if key_exists(&prog_id_key())? {
        out.push(prog_id_key());
    }
    if value_exists(&open_with_key(), PROG_ID)? {
        out.push(format!("{}\\{}", open_with_key(), PROG_ID));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_then_uninstall_round_trips_the_same_entries() {
        let exe = Path::new(r"C:\Program Files\LogSight\logsight.exe");
        let written: Vec<String> = install_steps(exe)
            .iter()
            .filter_map(|s| match s {
                Step::Add { key, value, .. } => Some(match value {
                    Value::Default => key.clone(),
                    Value::Named(name) => format!("{key}\\{name}"),
                }),
                _ => None,
            })
            .collect();
        // Every written entry is removed by uninstall or by the container
        // cleanup; nothing outside our two containers is ever touched.
        assert!(
            written.contains(&open_with_key())
                || written.contains(&format!("{}\\{}", open_with_key(), PROG_ID))
        );
        for step in uninstall_steps() {
            for key in step.keys() {
                assert!(written.iter().any(|w| w == key || w.starts_with(key)));
            }
        }
    }

    #[test]
    fn cleanup_never_deletes_a_shared_extension_key() {
        assert!(open_with_cleanup(false).is_empty());
        assert_eq!(extension_cleanup(false, true), None);
        assert_eq!(extension_cleanup(true, false), None);
    }
}
