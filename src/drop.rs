//! One drop gesture → one action.
//!
//! The decision is deliberately pure so the multi-file and folder branches can
//! be tested without a window: [`plan`] takes the dropped paths with the kind
//! the file system reported, and returns either "open this one exactly like
//! Ctrl+O" or "show this notice instead". The caller maps the result onto the
//! existing `App::open` path and the i18n catalogue; there is no second loader.

use std::path::{Path, PathBuf};

/// What a dropped path turned out to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A regular file (or a symlink to one): openable.
    File,
    /// A directory: refused, and said so.
    Directory,
    /// Missing, unreadable, or not a regular file.
    Other,
}

impl Kind {
    /// Classify a dropped path. Symlinks are followed, so a link to a log file
    /// behaves like the file itself.
    pub fn of(path: &Path) -> Kind {
        match std::fs::metadata(path) {
            Ok(meta) if meta.is_file() => Kind::File,
            Ok(meta) if meta.is_dir() => Kind::Directory,
            _ => Kind::Other,
        }
    }
}

/// One path from the drop event, already classified by the caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dropped {
    pub path: PathBuf,
    pub kind: Kind,
}

impl Dropped {
    pub fn of(path: &Path) -> Dropped {
        Dropped {
            path: path.to_path_buf(),
            kind: Kind::of(path),
        }
    }
}

/// What the drop should do. `more` counts the files that were ignored, so the
/// status bar can say "one file at a time" without the caller recounting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Plan {
    /// No path at all (a drop that carried only bytes): nothing to open.
    Nothing,
    Open {
        path: PathBuf,
        more: usize,
    },
    NotFile {
        path: PathBuf,
        kind: Kind,
    },
}

/// Drop → action. Only the first path counts: a multi-file drop opens the
/// first file and warns, and a folder-first drop explains instead of opening
/// something the user did not point at.
pub fn plan(files: &[Dropped]) -> Plan {
    let Some(first) = files.first() else {
        return Plan::Nothing;
    };
    match first.kind {
        Kind::File => Plan::Open {
            path: first.path.clone(),
            more: files.len() - 1,
        },
        Kind::Directory | Kind::Other => Plan::NotFile {
            path: first.path.clone(),
            kind: first.kind,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str) -> Dropped {
        Dropped {
            path: PathBuf::from(name),
            kind: Kind::File,
        }
    }

    #[test]
    fn empty_drop_is_nothing() {
        assert_eq!(plan(&[]), Plan::Nothing);
    }

    #[test]
    fn one_file_opens() {
        assert_eq!(
            plan(&[file("a.log")]),
            Plan::Open {
                path: PathBuf::from("a.log"),
                more: 0
            }
        );
    }

    #[test]
    fn only_the_first_file_opens() {
        let items = [file("a.log"), file("b.log")];
        assert_eq!(
            plan(&items),
            Plan::Open {
                path: PathBuf::from("a.log"),
                more: 1
            }
        );
    }
}
