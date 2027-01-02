use super::super::{Session, Size, session_scaling::wait_until};
use anyhow::Result;
use std::{
    fs::{self, File},
    os::windows::process::CommandExt,
    path::Path,
    process::Command,
    sync::{Arc, Mutex},
};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

#[test]
fn already_signalled_process_releases_native_wait() -> Result<()> {
    let mut child = Command::new("cmd.exe")
        .args(["/d", "/q", "/c", "exit", "0"])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()?;
    assert!(child.wait()?.success());
    let master = Arc::new(Mutex::new(None));
    assert!(super::windows::register(Box::new(child), master.clone()).is_ok());
    wait_until(
        || Arc::strong_count(&master) == 1,
        "Already-signalled native wait did not release its context",
    )
}

fn open(directory: &Path, mode: &str, marker: &str) -> Result<Session> {
    Session::open_with_transcript(
        "cmd.exe".into(),
        vec![
            "/d".into(),
            "/q".into(),
            mode.into(),
            format!("echo {marker}"),
        ],
        directory.to_string_lossy().into_owned(),
        Size::checked(80, 24)?,
        100,
        None,
        None,
    )
}

#[test]
fn rapid_local_process_exits_preserve_output_and_release_waits() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let sessions = (0..8)
        .map(|i| open(directory.path(), "/c", &format!("RELAY_EXIT_{i}")))
        .collect::<Result<Vec<_>>>()?;
    wait_until(
        || {
            sessions.iter().all(|session| {
                session.notifications().is_closed() && Arc::strong_count(&session.master) == 1
            })
        },
        "Exited processes did not release their waits and output handles",
    )?;
    for (i, session) in sessions.iter().enumerate() {
        assert!(session.snapshot(None, &mut Vec::new())?.ended);
        assert!(session.find_latest(&format!("RELAY_EXIT_{i}")).is_some());
    }
    Ok(())
}

#[test]
fn exiting_shell_drains_a_burst_to_the_transcript_in_order() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let transcript = directory.path().join("output.log");
    let session = Session::open_with_transcript(
        "cmd.exe".into(),
        [
            "/d",
            "/q",
            "/c",
            "for /l %i in (1,1,1500) do @echo RELAY_DRAIN_%i_abcdefghijklmnopqrstuvwxyz0123456789",
        ]
        .map(String::from)
        .into(),
        directory.path().to_string_lossy().into_owned(),
        Size::checked(80, 24)?,
        100,
        None,
        Some(File::create(&transcript)?),
    )?;
    wait_until(
        || session.notifications().is_closed(),
        "ConPTY output did not finish after the shell exited",
    )?;
    let text = fs::read_to_string(transcript)?;
    let numbers = text
        .lines()
        .filter_map(|line| line.strip_prefix("RELAY_DRAIN_"))
        .map(|line| line.split_once('_').unwrap().0.parse::<usize>())
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(numbers, (1..=1500).collect::<Vec<_>>());
    assert!(session.find_latest("RELAY_DRAIN_1500_").is_some());
    assert!(session.snapshot(None, &mut Vec::new())?.ended);
    Ok(())
}

#[test]
fn closing_and_dropping_local_sessions_releases_waits() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut session = open(directory.path(), "/k", "RELAY_CLOSE_READY")?;
    let dropped = open(directory.path(), "/k", "RELAY_DROP_READY")?;
    wait_until(
        || {
            session.find_latest("RELAY_CLOSE_READY").is_some()
                && dropped.find_latest("RELAY_DROP_READY").is_some()
        },
        "Local processes did not start",
    )?;
    let dropped_notifications = dropped.notifications();
    let dropped_master = Arc::downgrade(&dropped.master);
    drop(dropped);
    session.close();
    session.close();
    wait_until(
        || {
            session.notifications().is_closed()
                && Arc::strong_count(&session.master) == 1
                && dropped_notifications.is_closed()
                && dropped_master.upgrade().is_none()
        },
        "Closed or dropped local process retained its wait or output handles",
    )?;
    assert!(session.snapshot(None, &mut Vec::new())?.ended);
    assert!(session.find_latest("RELAY_CLOSE_READY").is_some());
    Ok(())
}
