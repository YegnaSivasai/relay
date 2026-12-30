use super::{SshPreferences, write_json};

#[test]
fn ssh_preferences_persist_and_bound_reconnect_attempts() -> gpui_kit::Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("ssh-session.json");
    let mut prefs = SshPreferences::read(&file)?;
    assert_eq!(prefs.keepalive.interval_seconds, 30);
    assert_eq!(prefs.keepalive.max_missed, 3);
    assert_eq!(
        (0..6).map(|i| prefs.retry_seconds(i)).collect::<Vec<_>>(),
        [Some(2), Some(4), Some(8), Some(16), Some(30), None]
    );
    prefs.attempts = 8;
    prefs.keepalive.interval_seconds = 0;
    prefs.keepalive.max_missed = 6;
    prefs.auto_reconnect = false;
    write_json(&file, &prefs)?;
    let mut loaded = SshPreferences::read(&file)?;
    assert_eq!(loaded.retry_seconds(0), None);
    assert_eq!(loaded.keepalive, prefs.keepalive);
    loaded.auto_reconnect = true;
    assert_eq!(loaded.retry_seconds(7), Some(30));
    assert_eq!(loaded.retry_seconds(8), None);
    Ok(())
}

#[test]
fn partial_ssh_preferences_use_defaults_and_clamp_invalid_counts() -> gpui_kit::Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("ssh-session.json");
    std::fs::write(&file, r#"{"attempts":100,"keepalive":{"max_missed":0}}"#)?;
    let prefs = SshPreferences::read(&file)?;
    assert!(prefs.auto_reconnect);
    assert_eq!(prefs.attempts, 10);
    assert_eq!(prefs.keepalive.interval_seconds, 30);
    assert_eq!(prefs.keepalive.max_missed, 1);
    Ok(())
}
