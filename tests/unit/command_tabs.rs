use super::{CommandTabs, Section};

#[test]
fn custom_tabs_survive_reload_and_keep_unassigned_commands_in_saved() {
    let mut tabs = CommandTabs::default();
    let section = tabs.create("  Build  ").unwrap();
    assert_eq!(tabs.names, ["Build"]);
    assert!(tabs.create("build").is_err());
    assert!(tabs.create("Git").is_err());
    assert!(tabs.create(" ").is_err());
    tabs.assignments.insert("cargo check".into(), 0);
    let data = serde_json::to_string(&tabs).unwrap();
    let restored: CommandTabs = serde_json::from_str(&data).unwrap();
    assert!(restored.section("cargo check") == section);
    assert!(restored.section("cargo fmt") == Section::Saved);
}

#[test]
fn deleting_a_custom_tab_returns_only_its_commands_to_saved() {
    let mut tabs = CommandTabs::default();
    tabs.create("Build").unwrap();
    tabs.create("Deploy").unwrap();
    tabs.create("Logs").unwrap();
    tabs.assignments.insert("cargo build".into(), 0);
    tabs.assignments.insert("deploy".into(), 1);
    tabs.assignments.insert("logs".into(), 2);
    assert!(tabs.rename(1, "build").is_err());
    tabs.rename(1, "Release").unwrap();
    assert!(tabs.section("deploy") == Section::Custom(1));
    tabs.delete(1).unwrap();
    assert_eq!(tabs.names, ["Build", "Logs"]);
    assert!(tabs.section("deploy") == Section::Saved);
    assert!(tabs.section("cargo build") == Section::Custom(0));
    assert!(tabs.section("logs") == Section::Custom(1));
}

#[test]
fn tab_order_survives_restart_rename_and_deletion_without_moving_commands() {
    let mut tabs: CommandTabs =
        serde_json::from_str(r#"{"names":["Build","Logs"],"assignments":{"compile":0,"tail":1}}"#)
            .unwrap();
    assert!(tabs.reorder("Logs", "Saved"));
    assert!(tabs.reorder("Git", "Recent"));
    let mut restored: CommandTabs =
        serde_json::from_str(&serde_json::to_string(&tabs).unwrap()).unwrap();
    assert!(restored.section("tail") == Section::Custom(1));
    restored.rename(1, "Output").unwrap();
    restored.delete(0).unwrap();
    restored.create("Tools").unwrap();
    let labels: Vec<_> = restored
        .ordered_tabs()
        .into_iter()
        .map(|(_, name)| name)
        .collect();
    assert_eq!(
        labels,
        [
            "Output", "Saved", "Git", "Recent", "Docker", "Linux", "Windows", "Tools"
        ]
    );
    assert!(restored.section("tail") == Section::Custom(0));
    assert!(restored.section("compile") == Section::Saved);
}

#[test]
fn last_library_tab_survives_reopen_and_follows_custom_tab_changes() {
    let mut tabs = CommandTabs::default();
    tabs.remember(Section::Group("Docker"));
    let mut restored: CommandTabs =
        serde_json::from_str(&serde_json::to_string(&tabs).unwrap()).unwrap();
    assert!(restored.restored_section(false) == Section::Group("Docker"));
    assert!(restored.restored_section(true) == Section::Group("Docker"));
    let custom = restored.create("Build").unwrap();
    restored.remember(custom);
    restored.rename(0, "Compile").unwrap();
    assert!(restored.restored_section(false) == custom);
    restored.delete(0).unwrap();
    assert!(restored.restored_section(true) == Section::Saved);
}

#[test]
fn saved_command_can_retry_a_failed_tab_assignment() -> anyhow::Result<()> {
    use super::save_command;
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("snippets.json");
    let tab_path = folder.path().join("tabs.json");
    let mut tabs = CommandTabs::default();
    let section = tabs.create("Fixtures")?;
    for (original, template) in [(None, "echo first"), (Some("echo first"), "echo second")] {
        let (saved, warning) = save_command(&path, original, template, section, &mut tabs, |_| {
            anyhow::bail!("Fixture tab write failed")
        })?;
        assert!(warning.is_some());
        assert_eq!(saved, [template]);
        assert!(tabs.section(template) == section);
        let (retried, warning) = save_command(
            &path,
            Some(template),
            template,
            section,
            &mut tabs,
            |state| crate::write_json(&tab_path, state),
        )?;
        assert!(warning.is_none());
        assert_eq!(retried, saved);
        let restored: CommandTabs = crate::read_json(&tab_path)?;
        assert_eq!(restored.assignments.len(), 1);
        assert!(restored.section(template) == section);
    }
    Ok(())
}
