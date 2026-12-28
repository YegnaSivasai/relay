use super::*;
use crate::profiles::{Profiles, SshProfile};

#[test]
fn identity_separates_profiles_hosts_users_and_ports_but_survives_rename() {
    let mut profile = Profiles::default().default_profile().clone();
    let local = connection_key(&profile);
    profile.transport = Transport::Ssh(SshProfile::password_login(
        "example.invalid".into(),
        "user".into(),
        22,
        String::new(),
    ));
    let key = connection_key(&profile);
    assert_ne!(key, local);
    profile.name = "Renamed".into();
    assert_eq!(key, connection_key(&profile));
    for (host, user, port) in [
        ("other.invalid", "user", 22),
        ("example.invalid", "root", 22),
        ("example.invalid", "user", 2222),
    ] {
        let mut other = profile.clone();
        other.transport = Transport::Ssh(SshProfile::password_login(
            host.into(),
            user.into(),
            port,
            String::new(),
        ));
        assert_ne!(key, connection_key(&other));
    }
    profile.id.push_str("-other");
    assert_ne!(key, connection_key(&profile));
}

#[test]
fn encrypted_history_round_trip_is_bounded_and_connection_scoped() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    for n in 0..32 {
        update(
            dir,
            "first",
            Some((format!("echo fixture-{n}"), local_timestamp())),
        )
        .unwrap();
    }
    update(
        dir,
        "first",
        Some(("echo fixture-20".into(), local_timestamp())),
    )
    .unwrap();
    update(
        dir,
        "second",
        Some(("git status".into(), local_timestamp())),
    )
    .unwrap();
    let path = dir.join("first");
    let entries = load(&path, "first").unwrap();
    assert_eq!(entries.len(), LIMIT);
    assert_eq!(entries[0].command(), "echo fixture-20");
    assert_eq!(entries[1].command(), "echo fixture-31");
    assert!(!String::from_utf8_lossy(&std::fs::read(&path).unwrap()).contains("fixture"));
    assert!(load(&path, "second").is_err());
    update(dir, "first", None).unwrap();
    assert!(load(&path, "first").unwrap().is_empty());
    assert_eq!(
        load(&dir.join("second"), "second").unwrap()[0].command(),
        "git status"
    );
}

#[test]
fn restart_restores_only_submitted_commands_and_clear_survives_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let profile = Profiles::default().default_profile().clone();
    let start = || {
        let (queue, jobs) = async_channel::bounded(32);
        (
            Store {
                queue,
                open: HashMap::new(),
            },
            jobs,
        )
    };
    let flush = |jobs: &async_channel::Receiver<Job>| {
        while let Ok(job) = jobs.try_recv() {
            job.run(dir.path()).unwrap();
        }
    };
    {
        let (mut store, jobs) = start();
        let first = History::connect(&profile, &mut store);
        let second = History::connect(&profile, &mut store);
        first.remember("git status".into(), true);
        first.remember("kubectl get pods".into(), true);
        first.remember("echo {{value}}".into(), false);
        first.remember("export TOKEN=".into(), true);
        assert_eq!(second.read().entries.len(), 3);
        drop((first, second, store));
        flush(&jobs);
    }
    let (mut store, jobs) = start();
    let reopened = History::connect(&profile, &mut store);
    let mut other = profile.clone();
    other.id.push_str("-isolated");
    let isolated = History::connect(&other, &mut store);
    flush(&jobs);
    assert_eq!(reopened.read().entries, ["kubectl get pods", "git status"]);
    assert!(isolated.read().entries.is_empty());
    reopened.clear();
    flush(&jobs);
    drop(reopened);
    let fresh = History::connect(&profile, &mut store);
    flush(&jobs);
    assert!(fresh.read().entries.is_empty());
}

#[test]
fn command_history_repeating_latest_command_keeps_the_existing_string() {
    let mut entries = vec!["echo latest".to_owned(), "echo older".to_owned()];
    let original = entries[0].as_ptr();
    promote(&mut entries, "echo latest".to_owned());
    assert_eq!(entries[0].as_ptr(), original);
    assert_eq!(entries, ["echo latest", "echo older"]);
}

#[test]
fn command_history_without_storage_keeps_owned_commands_and_bounds_entries() {
    let history = History::default();
    let command = String::from("echo hello");
    let original = command.as_ptr();
    history.remember(command, true);
    assert_eq!(history.read().entries[0].as_ptr(), original);
    for index in 0..LIMIT {
        history.remember(format!("echo {index}"), false);
    }
    let state = history.read();
    assert_eq!(state.entries.len(), LIMIT);
    assert_eq!(state.entries.last().unwrap(), "echo 0");
}

#[test]
fn command_history_timestamp_refreshes_and_preserves_legacy_entries() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("fixture");
    let mut legacy = serde_json::to_vec(&["git status"]).unwrap();
    std::fs::write(
        &path,
        protect(&mut legacy, "fixture", true).unwrap().as_slice(),
    )
    .unwrap();
    assert!(matches!(
        load(&path, "fixture").unwrap()[0],
        Record::Legacy(_)
    ));
    for stamp in ["2026-12-01 10:00:00", "2026-12-01 10:01:00"] {
        update(
            temp.path(),
            "fixture",
            Some(("git status".into(), stamp.into())),
        )
        .unwrap();
        let rows = load(&path, "fixture").unwrap();
        assert!(matches!(rows.as_slice(), [Record::Timed { timestamp, .. }] if timestamp == stamp));
    }
}
