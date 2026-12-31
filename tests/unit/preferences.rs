use super::{SETTINGS, Value, fs, load_document, migrate_preferences, read_json, write_json};
use serde_json::json;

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
