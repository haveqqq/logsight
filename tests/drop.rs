//! The drop gesture decides between "open exactly like Ctrl+O" and one clear
//! notice. The decision is pure: no UI, no i18n and — except for `Kind::of`,
//! which is the one deliberate file-system probe — no I/O.

use std::path::PathBuf;

use logsight::drop::{self, Dropped, Kind, Plan};

fn dropped(name: &str, kind: Kind) -> Dropped {
    Dropped {
        path: PathBuf::from(name),
        kind,
    }
}

fn file(name: &str) -> Dropped {
    dropped(name, Kind::File)
}

#[test]
fn nothing_dropped_does_nothing() {
    assert_eq!(drop::plan(&[]), Plan::Nothing);
}

#[test]
fn one_file_opens_and_says_nothing() {
    assert_eq!(
        drop::plan(&[file("app.log")]),
        Plan::Open {
            path: PathBuf::from("app.log"),
            more: 0,
        }
    );
}

#[test]
fn several_files_open_only_the_first_and_count_the_rest() {
    let items = [file("a.log"), file("b.log"), file("c.log")];
    assert_eq!(
        drop::plan(&items),
        Plan::Open {
            path: PathBuf::from("a.log"),
            more: 2,
        }
    );
}

#[test]
fn a_folder_is_refused_instead_of_opened() {
    assert_eq!(
        drop::plan(&[dropped("logs", Kind::Directory)]),
        Plan::NotFile {
            path: PathBuf::from("logs"),
            kind: Kind::Directory,
        }
    );
}

#[test]
fn a_missing_or_special_path_is_refused() {
    assert_eq!(
        drop::plan(&[dropped("gone.log", Kind::Other)]),
        Plan::NotFile {
            path: PathBuf::from("gone.log"),
            kind: Kind::Other,
        }
    );
}

#[test]
fn the_first_path_decides_even_when_a_real_file_follows() {
    // A folder dragging a file along must not silently open the file: the
    // user dropped a folder, so the answer is the folder notice.
    let items = [dropped("logs", Kind::Directory), file("app.log")];
    assert_eq!(
        drop::plan(&items),
        Plan::NotFile {
            path: PathBuf::from("logs"),
            kind: Kind::Directory,
        }
    );
}

#[test]
fn a_file_first_still_opens_when_a_folder_rides_along() {
    let items = [file("app.log"), dropped("logs", Kind::Directory)];
    assert_eq!(
        drop::plan(&items),
        Plan::Open {
            path: PathBuf::from("app.log"),
            more: 1,
        }
    );
}

#[test]
fn kind_of_sees_real_files_and_folders() {
    let dir = std::env::temp_dir().join("logsight-drop-test");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let log = dir.join("app.log");
    std::fs::write(&log, "INFO hello\n").unwrap();

    assert_eq!(Kind::of(&log), Kind::File);
    assert_eq!(Kind::of(&dir), Kind::Directory);
    assert_eq!(Kind::of(&dir.join("missing.log")), Kind::Other);

    let _ = std::fs::remove_dir_all(&dir);
}
