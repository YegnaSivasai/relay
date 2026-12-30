use super::*;

#[test]
fn renaming_and_removing_a_folder_only_changes_folder_membership() -> Result<()> {
    let saved: SavedLogins = toml::from_str(
        r#"
folders = ["Work", "Home"]
hidden_empty_folders = ["Work"]
[[profiles]]
id = "fixture"
name = "Fixture login"
[profiles.transport]
type = "ssh"
host = "fixture.invalid"
user = "example"
[folder_by_login]
fixture = "Work"
"#,
    )?;
    let profile = toml::to_string(&saved.profiles[0])?;
    assert!(saved.with_folder_name(Some("Work"), "home").is_err());

    let renamed = saved.with_folder_name(Some("Work"), "Production")?;
    assert_eq!(renamed.folders, ["Production", "Home"]);
    assert_eq!(renamed.folder_for("fixture"), Some("Production"));
    assert!(renamed.hides_empty_folder("Production"));
    assert!(!renamed.hides_empty_folder("Work"));
    assert_eq!(toml::to_string(&renamed.profiles[0])?, profile);

    let removed = renamed.without_folder("Production");
    assert_eq!(removed.folders, ["Home"]);
    assert_eq!(removed.folder_for("fixture"), None);
    assert!(!removed.hides_empty_folder("Production"));
    assert_eq!(toml::to_string(&removed.profiles[0])?, profile);
    Ok(())
}

#[test]
fn a_legacy_custom_default_merges_into_the_builtin_folder() -> Result<()> {
    let mut saved: SavedLogins = toml::from_str(
        r#"
profiles = []
folders = ["default", "Work"]
hidden_empty_folders = ["default", "Work"]
[folder_by_login]
first = "default"
second = "Work"
"#,
    )?;
    saved.merge_default_folder();
    assert_eq!(saved.folders, ["Work"]);
    assert!(!saved.folder_by_login.contains_key("first"));
    assert_eq!(saved.folder_for("second"), Some("Work"));
    assert_eq!(saved.hidden_empty_folders, BTreeSet::from(["Work".into()]));
    assert!(saved.with_folder_name(None, "Default").is_err());
    Ok(())
}

#[test]
fn bulk_import_preserves_first_login_and_skips_duplicates_without_writing() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("ssh-logins.toml");
    let mut saved = SavedLogins::default().with_fixture_path(path.clone());
    let profile = |id: &str, name: &str| -> Profile {
        Profile {
            id: id.into(),
            name: name.into(),
            cwd: None,
            env: Default::default(),
            color_scheme: None,
            scrollback: 5000,
            transport: Transport::Ssh(SshProfile::password_login(
                "fixture.invalid".into(),
                "test".into(),
                22,
                String::new(),
            )),
        }
    };
    assert_eq!(
        saved.extend(vec![
            profile("a", "first"),
            profile("a", "duplicate"),
            profile("b", "second")
        ])?,
        (2, 1)
    );
    let bytes = std::fs::read(&path)?;
    assert_eq!(
        saved.extend(vec![profile("b", "ignored"), profile("a", "ignored")])?,
        (0, 2)
    );
    assert_eq!(std::fs::read(&path)?, bytes);
    assert_eq!(
        saved.extend(vec![profile("b", "ignored"), profile("c", "third")])?,
        (1, 1)
    );
    assert_eq!(
        saved
            .profiles
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>(),
        ["first", "second", "third"]
    );
    Ok(())
}
