//! Windows file association: the registry layout and the `reg.exe` argv are
//! built by pure functions, so quoting and the exact key list are testable
//! without writing to a real hive.

use std::path::PathBuf;

use logsight::assoc::{self, RegType, Step, Value};

fn exe() -> PathBuf {
    PathBuf::from(r"C:\Program Files\LogSight\logsight.exe")
}

fn add_step(key: &str, steps: &[Step]) -> Step {
    steps
        .iter()
        .find(|s| matches!(s, Step::Add { key: k, .. } if k == key))
        .cloned()
        .unwrap_or_else(|| panic!("no add step for {key}"))
}

#[test]
fn open_command_quotes_the_exe_and_passes_the_file_once() {
    assert_eq!(
        assoc::open_command(&exe()),
        r#""C:\Program Files\LogSight\logsight.exe" "%1""#
    );
    // Quoting is balanced even for a space-free path: Explorer may pass a path
    // with spaces later, and the exe is always quoted.
    let plain = assoc::open_command(std::path::Path::new(r"C:\LogSight\logsight.exe"));
    assert_eq!(plain, r#""C:\LogSight\logsight.exe" "%1""#);
    assert_eq!(plain.matches('"').count(), 4);
    assert_eq!(plain.matches("%1").count(), 1);
}

#[test]
fn every_key_lives_in_the_user_hive() {
    let keys = [
        assoc::prog_id_key(),
        assoc::command_key(),
        assoc::icon_key(),
        assoc::open_with_key(),
        assoc::log_extension_key(),
    ];
    for key in keys {
        assert!(
            key.starts_with(r"HKCU\Software\Classes"),
            "{key} escaped the user hive"
        );
        assert!(!key.starts_with("HKLM"), "{key} is machine scope");
    }
    assert_eq!(assoc::prog_id_key(), r"HKCU\Software\Classes\LogSight.log");
    assert_eq!(
        assoc::command_key(),
        r"HKCU\Software\Classes\LogSight.log\shell\open\command"
    );
    assert_eq!(
        assoc::icon_key(),
        r"HKCU\Software\Classes\LogSight.log\DefaultIcon"
    );
    assert_eq!(
        assoc::open_with_key(),
        r"HKCU\Software\Classes\.log\OpenWithProgids"
    );
    assert_eq!(assoc::log_extension_key(), r"HKCU\Software\Classes\.log");
}

#[test]
fn install_writes_progid_icon_command_and_an_open_with_entry() {
    let steps = assoc::install_steps(&exe());

    let command = add_step(&assoc::command_key(), &steps);
    assert_eq!(
        command,
        Step::Add {
            key: assoc::command_key(),
            value: Value::Default,
            kind: RegType::Sz,
            data: assoc::open_command(&exe()),
        }
    );
    let icon = add_step(&assoc::icon_key(), &steps);
    assert_eq!(
        icon,
        Step::Add {
            key: assoc::icon_key(),
            value: Value::Default,
            kind: RegType::Sz,
            data: assoc::icon(&exe()),
        }
    );
    assert_eq!(
        assoc::icon(&exe()),
        r#""C:\Program Files\LogSight\logsight.exe",0"#
    );

    // The extension itself is never written: only our ProgID is offered in
    // `OpenWithProgids`, and that value is REG_NONE with no data, exactly what
    // Explorer writes for a ProgID-only association.
    let entry = add_step(&assoc::open_with_key(), &steps);
    assert_eq!(
        entry,
        Step::Add {
            key: assoc::open_with_key(),
            value: Value::Named(assoc::PROG_ID.to_string()),
            kind: RegType::None,
            data: String::new(),
        }
    );

    for step in &steps {
        match step {
            Step::Add { key, .. } | Step::Query { key } | Step::QueryValue { key, .. } => {
                assert_ne!(key, &assoc::log_extension_key(), "writes .log itself");
            }
            Step::DeleteKey { key } | Step::DeleteValue { key, .. } => {
                panic!("install deletes {key}")
            }
        }
    }
}

#[test]
fn argv_passes_the_command_as_one_argument() {
    let command = assoc::open_command(&exe());
    let argv = add_step(&assoc::command_key(), &assoc::install_steps(&exe())).argv();

    assert_eq!(argv[0], "add");
    assert!(argv.contains(&"/ve".to_string()), "{argv:?}");
    assert!(argv.contains(&"/f".to_string()), "{argv:?}");
    let data = argv.iter().position(|a| a == "/d").expect("missing /d");
    // `Command` quotes argv itself; we must not double-quote the command value.
    assert_eq!(argv[data + 1], command);
    assert_eq!(argv.iter().filter(|a| **a == command).count(), 1);
}

#[test]
fn open_with_entry_is_reg_none_and_has_no_data() {
    let argv = add_step(&assoc::open_with_key(), &assoc::install_steps(&exe())).argv();
    let value = argv.iter().position(|a| a == "/v").expect("missing /v");
    assert_eq!(argv[value + 1], assoc::PROG_ID.to_string());
    let kind = argv.iter().position(|a| a == "/t").expect("missing /t");
    assert_eq!(argv[kind + 1], "REG_NONE");
    let data = argv.iter().position(|a| a == "/d").expect("missing /d");
    assert_eq!(argv[data + 1], "", "REG_NONE entries carry no data");
}

#[test]
fn uninstall_removes_only_what_install_added() {
    let steps = assoc::uninstall_steps();
    assert_eq!(
        steps,
        vec![
            Step::DeleteValue {
                key: assoc::open_with_key(),
                name: assoc::PROG_ID.to_string(),
            },
            Step::DeleteKey {
                key: assoc::prog_id_key(),
            },
        ]
    );
    for step in &steps {
        for key in step.keys() {
            assert!(
                key.starts_with(r"HKCU\Software\Classes"),
                "{key} escaped the user hive"
            );
            assert_ne!(key, &assoc::log_extension_key(), "deletes .log blindly");
        }
        assert!(step.argv().contains(&"/f".to_string()), "not forced");
    }
}

#[test]
fn only_the_containers_we_filled_are_removed() {
    // `OpenWithProgids` still lists another app: keep the key.
    assert!(assoc::open_with_cleanup(false).is_empty());
    // It only held our entry: the empty container goes.
    assert_eq!(
        assoc::open_with_cleanup(true),
        vec![Step::DeleteKey {
            key: assoc::open_with_key(),
        }]
    );
    // `.log` keeps whatever else lives there — a default handler, another
    // ProgID, another subkey — so it is only removed when both are empty.
    assert_eq!(assoc::extension_cleanup(true, false), None);
    assert_eq!(assoc::extension_cleanup(false, true), None);
    assert_eq!(
        assoc::extension_cleanup(true, true),
        Some(Step::DeleteKey {
            key: assoc::log_extension_key(),
        })
    );
}

#[test]
fn queries_are_read_only_and_force_nothing() {
    let step = Step::Query {
        key: assoc::prog_id_key(),
    };
    assert_eq!(step.argv(), vec!["query".to_string(), assoc::prog_id_key()]);
    assert!(!step.argv().contains(&"/f".to_string()));

    let value = Step::QueryValue {
        key: assoc::open_with_key(),
        name: assoc::PROG_ID.to_string(),
    };
    assert_eq!(
        value.argv(),
        vec![
            "query".to_string(),
            assoc::open_with_key(),
            "/v".to_string(),
            assoc::PROG_ID.to_string()
        ]
    );
    assert!(!value.argv().contains(&"/f".to_string()));
}
