use super::migrate_preferences;
use std::{fs, io};

#[test]
fn fresh_profile_ignores_sibling_installation() -> io::Result<()> {
    let fixture = tempfile::tempdir()?;
    let legacy = fixture.path().join("Tabby Native");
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
