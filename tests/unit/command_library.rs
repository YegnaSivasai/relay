use super::{EntryRef, MY_COMMANDS, Search, entries, expand, parameters, powershell_payload};
use base64::{Engine, engine::general_purpose::STANDARD};

#[test]
fn command_library_filters_built_ins_and_saved_commands() {
    let saved = ["docker inspect web".to_owned(), "Get-Date".to_owned()];
    let commands: Vec<_> = entries(&saved).collect();
    let mut search = Search::new("DOCKER logs");
    let filtered: Vec<_> = commands
        .iter()
        .filter(|entry| search.matches(**entry, Some("Docker")))
        .collect();
    assert_eq!(filtered.len(), 1);
    assert_eq!(
        filtered[0].template,
        "docker logs -f --tail 100 {{container}}"
    );
    assert_eq!(
        commands
            .iter()
            .filter(|entry| Search::new("").matches(**entry, Some(MY_COMMANDS)))
            .count(),
        saved.len()
    );
    assert!(
        !commands
            .iter()
            .any(|entry| Search::new("docker").matches(*entry, Some("Git")))
    );
}

#[test]
fn command_library_requires_safe_values_for_each_distinct_parameter() {
    let template = "docker inspect {{container}} {{other}} {{container}}";
    assert_eq!(parameters(template).unwrap(), ["container", "other"]);
    assert_eq!(
        expand(template, |name| match name {
            "container" => Some("web-1"),
            "other" => Some("my-app:latest"),
            _ => None,
        })
        .unwrap(),
        "docker inspect web-1 my-app:latest web-1"
    );
    for value in ["", "--help", "a; whoami", "$(whoami)", "a\r\nwhoami", "x y"] {
        assert!(expand("docker inspect {{container}}", |_| Some(value)).is_err());
    }
    assert!(expand("docker inspect {{container}}", |_| None).is_err());
    assert!(parameters("docker inspect {{container").is_err());
    assert!(parameters("whoami\nwhoami").is_err());
}

#[test]
fn command_library_encodes_local_powershell_commands_without_argument_splitting() {
    let command = "Write-Output 'Résumé and \"quotes\"'";
    let payload = STANDARD.decode(powershell_payload(command)).unwrap();
    let (pairs, remainder) = payload.as_chunks::<2>();
    assert!(
        remainder.is_empty(),
        "UTF-16 payload must contain complete code units"
    );
    let decoded = String::from_utf16(
        &pairs
            .iter()
            .copied()
            .map(u16::from_le_bytes)
            .collect::<Vec<_>>(),
    )
    .unwrap();
    assert_eq!(decoded, command);
}

#[test]
fn command_library_edits_and_deletes_saved_commands_on_disk() {
    use crate::terminal_view::commands::{SnippetChange, save_snippets};

    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("snippets.json");
    crate::write_json(&path, &vec!["Get-Date", "whoami", "git status"]).unwrap();

    let edited = save_snippets(
        &path,
        SnippetChange::Edit {
            original: "whoami",
            replacement: "hostname",
        },
    )
    .unwrap();
    assert_eq!(edited, ["Get-Date", "hostname", "git status"]);
    let on_disk: Vec<String> = crate::read_json(&path).unwrap();
    assert_eq!(on_disk, edited);

    let remaining = save_snippets(&path, SnippetChange::Delete("hostname")).unwrap();
    assert_eq!(remaining, ["Get-Date", "git status"]);
    let on_disk: Vec<String> = crate::read_json(&path).unwrap();
    assert_eq!(on_disk, remaining);
}

#[test]
fn command_library_keeps_saved_commands_when_an_edit_is_rejected() {
    use crate::terminal_view::commands::{SnippetChange, save_snippets};

    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("snippets.json");
    let original = vec!["Get-Date", "whoami"];
    crate::write_json(&path, &original).unwrap();

    assert!(
        save_snippets(
            &path,
            SnippetChange::Edit {
                original: "whoami",
                replacement: "Get-Date"
            }
        )
        .is_err()
    );
    assert!(
        save_snippets(
            &path,
            SnippetChange::Edit {
                original: "whoami",
                replacement: "hostname\nwhoami"
            }
        )
        .is_err()
    );
    assert!(save_snippets(&path, SnippetChange::Delete("missing")).is_err());
    assert_eq!(
        save_snippets(
            &path,
            SnippetChange::Edit {
                original: "whoami",
                replacement: "whoami"
            }
        )
        .unwrap(),
        original
    );
    assert_eq!(crate::read_json::<Vec<String>>(&path).unwrap(), original);
}

#[test]
fn command_library_preview_matches_encoded_powershell_limit() {
    for (character, count) in [("a", 11_250), ("界", 11_250), ("🚀", 5_625)] {
        let exact = character.repeat(count);
        let over = format!("{exact}x");
        assert_eq!(powershell_payload(&exact).len(), 30_000);
        assert!(super::payload_fits(&exact));
        assert!(!super::payload_fits(&over));
        assert!(powershell_payload(&over).len() > 30_000);
    }
    for sample in ["", "x", "xy", "xyz", "abc🚀"] {
        assert!(super::payload_fits(sample));
    }
}

#[test]
fn command_library_blank_search_still_respects_group() {
    let saved = ["echo hello".to_owned()];
    let filtered: Vec<_> = entries(&saved)
        .filter(|entry| Search::new("  \t ").matches(*entry, Some(MY_COMMANDS)))
        .collect();
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].template, saved[0]);
}

#[test]
fn command_search_reuses_buffer_without_leaking_previous_matches() {
    let saved = ["echo CAFÉ".to_owned(), "echo OTHER".to_owned()];
    let mut search = Search::new("  CaFé saved ");
    let matches: Vec<_> = entries(&saved)
        .filter(|entry| search.matches(*entry, Some(MY_COMMANDS)))
        .map(EntryRef::into_owned)
        .collect();
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].template, saved[0]);

    let mut search = Search::new("docker LOGS");
    assert_eq!(
        entries(&saved)
            .filter(|entry| search.matches(*entry, None))
            .count(),
        1
    );
}

#[test]
fn library_repeated_parameters_respect_the_expanded_command_limit() {
    assert_eq!(
        expand("echo {{value}} {{value}}", |_| Some("a")).unwrap(),
        "echo a a"
    );
    let template = "{{value}}".repeat(500);
    let value = "x".repeat(200);
    assert!(expand(&template, |_| Some(&value)).is_err());
    assert!(expand("echo {{value}}", |_| Some("foo\nbar")).is_err());
}

#[test]
fn adding_snippets_promotes_duplicates_and_creates_missing_folders() -> anyhow::Result<()> {
    use crate::terminal_view::commands::{SnippetChange, save_snippets};
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("profile").join("snippets.json");
    for command in ["echo first", "echo second", "echo first"] {
        save_snippets(&path, SnippetChange::Add(command))?;
    }
    assert_eq!(
        crate::read_json::<Vec<String>>(&path)?,
        ["echo first", "echo second"]
    );
    Ok(())
}
