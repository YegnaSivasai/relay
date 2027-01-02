use super::{SETTINGS, Value, fs, load_document, migrate_preferences, read_json, write_json};
use serde_json::json;

#[test]
fn quick_switcher_migrates_and_saves_in_settings() -> gpui_kit::Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let legacy = dir.join("quick-switcher.json");
    let settings = dir.join("settings.json");
    fs::write(&settings, r#"{"compact-mode":true}"#)?;
    fs::write(&legacy, r#"["quick-switcher","ssh-tunnels"]"#)?;
    migrate_preferences(dir)?;
    assert_eq!(
        load_document(&settings)?["quick-switcher"],
        json!(["quick-switcher", "ssh-tunnels"])
    );
    assert!(dir.join("legacy-preferences/quick-switcher.json").exists());

    write_json(&legacy, &["commands"])?;
    migrate_preferences(dir)?;
    assert!(!legacy.exists());
    assert_eq!(
        read_json::<Value>(&settings)?,
        json!({"compact-mode":true,"quick-switcher":["commands"]})
    );
    Ok(())
}

#[test]
fn migration_preserves_values_and_leaves_user_content_alone() -> gpui_kit::Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    fs::write(
        dir.join("settings.json"),
        r#"{"custom":42,"compact-mode":false}"#,
    )?;
    fs::write(dir.join("compact-mode.json"), "true")?;
    fs::write(dir.join("session-logging.json"), "invalid")?;
    fs::write(dir.join("snippets.json"), "[]")?;
    fs::write(dir.join("terminal-font-size.json"), "17")?;
    fs::write(dir.join("recent-profiles.json"), r#"["profile"]"#)?;
    migrate_preferences(dir)?;
    migrate_preferences(dir)?;
    assert_eq!(
        read_json::<Value>(&dir.join("settings.json"))?,
        json!({"custom":42,"compact-mode":false,"terminal-font-size":17})
    );
    assert_eq!(
        read_json::<Value>(&dir.join("state.json"))?,
        json!({"recent-profiles":["profile"]})
    );
    assert!(
        dir.join("legacy-preferences/terminal-font-size.json")
            .exists()
    );
    assert!(!dir.join("terminal-font-size.json").exists());
    assert!(dir.join("snippets.json").exists());
    assert!(read_json::<Option<bool>>(&dir.join("session-logging.json")).is_err());
    Ok(())
}

#[test]
fn concurrent_updates_preserve_siblings_and_back_up_previous_document() -> gpui_kit::Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    std::thread::scope(|scope| {
        for name in SETTINGS {
            scope.spawn(move || write_json(&dir.join(name), &true).unwrap());
        }
    });
    assert_eq!(
        load_document(&dir.join("settings.json"))?.len(),
        SETTINGS.len()
    );
    assert_eq!(
        load_document(&dir.join("settings.json.bak"))?.len(),
        SETTINGS.len() - 1
    );
    fs::write(dir.join("settings.json"), "broken")?;
    assert!(write_json(&dir.join("compact-mode.json"), &false).is_err());
    assert_eq!(fs::read_to_string(dir.join("settings.json"))?, "broken");
    Ok(())
}

#[test]
fn visibility_moves_out_of_state_and_survives_reset() -> gpui_kit::Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    fs::write(
        dir.join("state.json"),
        r#"{"connection-folder-visibility":{"hide_empty_ssh":true,"hide_empty_ec2":true},"extra":3}"#,
    )?;
    fs::write(dir.join("hide-empty-connection-folders.json"), "false")?;
    let mut notes = Vec::new();
    super::migrate(dir, &mut notes)?;
    assert!(notes.iter().any(|note| note.contains("takes precedence")));
    assert_eq!(load_document(&dir.join("state.json"))?["extra"], 3);
    assert_eq!(load_document(&dir.join("state.json"))?.len(), 1);
    fs::remove_file(dir.join("state.json"))?;
    assert!(read_json::<bool>(
        &dir.join("hide-empty-default-folder.json")
    )?);
    Ok(())
}

#[test]
fn recovery_preserves_damage_and_rejects_invalid_or_stale_backups() -> gpui_kit::Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    for name in ["settings.json", "state.json"] {
        let path = dir.join(name);
        let backup = path.with_extension("json.bak");
        fs::write(&path, "broken")?;
        fs::write(&backup, "[]")?;
        assert!(super::restore(dir, name).is_err());
        assert_eq!(fs::read(&path)?, b"broken");
        fs::write(&backup, r#"{"custom":true}"#)?;
        super::restore(dir, name)?;
        assert_eq!(load_document(&path)?["custom"], true);
        assert!(super::restore(dir, name).is_err());
        assert!(fs::read_dir(dir)?.flatten().any(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(&format!("{name}.damaged-"))
                && fs::read(entry.path()).unwrap() == b"broken"
        }));
    }
    Ok(())
}

#[test]
fn first_preference_write_creates_the_profile_and_uses_the_expected_document()
-> gpui_kit::Result<()> {
    let root = tempfile::tempdir()?;
    for (name, document) in [
        ("command-tabs.json", "state.json"),
        ("wave-settings.json", "settings.json"),
        (super::SETTINGS_SIDEBAR_PREFERENCE, "state.json"),
        ("quick-switcher.json", "settings.json"),
    ] {
        let directory = root.path().join(name).join("profile");
        let path = directory.join(name);
        write_json(&path, &42)?;
        assert_eq!(read_json::<u32>(&path)?, 42);
        assert_eq!(
            load_document(&directory.join(document))?[name.trim_end_matches(".json")],
            json!(42)
        );
        assert!(!path.exists());
    }
    Ok(())
}
