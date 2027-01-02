use super::migrate_preferences;
use std::{fs, io};

#[test]
fn fresh_profile_ignores_sibling_installation() -> io::Result<()> {
    let fixture = tempfile::tempdir()?;
    let legacy = fixture.path().join("OldProfile");
    let current = fixture.path().join("Relay");
    fs::create_dir_all(legacy.join("ec2-host-keys"))?;
    fs::write(legacy.join("ssh-logins.toml"), "old profiles")?;
    fs::write(legacy.join("startup-profile.json"), "null")?;
    fs::write(legacy.join("recent-profiles.json"), "[]")?;
    fs::write(legacy.join("ec2-host-keys/host.pin"), "fixture")?;

    migrate_preferences(&current);
    assert!(!current.exists());
    fs::create_dir(&current)?;
    migrate_preferences(&current);
    assert!(
        fs::read_dir(&current)?
            .all(|entry| entry.is_ok_and(|file| file.file_name() == ".preferences.lock"))
    );
    Ok(())
}

#[test]
fn failed_replacement_keeps_the_previous_file() -> gpui_kit::Result<()> {
    use std::io::Write;
    let fixture = tempfile::tempdir()?;
    let path = fixture.path().join("profile");
    fs::write(&path, "original")?;

    let failure = super::replace_file(&path, |file| {
        file.write_all(b"partial")?;
        Err(io::Error::other("writer failed").into())
    });

    assert!(failure.is_err());
    assert_eq!(fs::read(&path)?, b"original");
    assert_eq!(fs::read_dir(fixture.path())?.count(), 1);
    Ok(())
}
