use anyhow::{Result, ensure};
use regex::Regex;
use std::sync::LazyLock;

use crate::terminal_view::commands::valid_snippet;

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Entry {
    pub name: String,
    pub template: String,
    pub group: &'static str,
}

pub(super) const MY_COMMANDS: &str = "Saved";
pub(super) const GROUPS: [&str; 4] = ["Docker", "Git", "Linux", "Windows"];

const BUILT_INS: &[(&str, &str, &str)] = &[
    ("Windows", "System information", "systeminfo"),
    ("Windows", "Running processes", "tasklist"),
    ("Windows", "List files", "Get-ChildItem"),
    (
        "Windows",
        "File system drives",
        "Get-PSDrive -PSProvider FileSystem",
    ),
    ("Windows", "List services", "Get-Service"),
    ("Windows", "Show a service", "Get-Service -Name {{service}}"),
    ("Windows", "Network configuration", "ipconfig /all"),
    ("Windows", "Resolve a hostname", "nslookup {{hostname}}"),
    ("Windows", "Current user", "whoami"),
    ("Windows", "Local accounts", "net user"),
    (
        "Windows",
        "Fetch response headers",
        "curl.exe --head https://{{hostname}}",
    ),
    ("Linux", "List files", "ls -lah"),
    ("Linux", "Current directory", "pwd"),
    ("Linux", "Disk usage", "df -h"),
    ("Linux", "Memory usage", "free -h"),
    ("Linux", "Running processes", "ps aux"),
    ("Linux", "System information", "uname -a"),
    ("Linux", "Network addresses", "ip address show"),
    ("Linux", "Service status", "systemctl status {{service}}"),
    ("Docker", "All containers", "docker ps -a"),
    (
        "Docker",
        "Live logs",
        "docker logs -f --tail 100 {{container}}",
    ),
    (
        "Docker",
        "Shell in a container",
        "docker exec -it {{container}} sh",
    ),
    (
        "Docker",
        "Start or update with Compose",
        "docker compose up -d",
    ),
    ("Docker", "Space used by Docker", "docker system df"),
    ("Git", "Working tree status", "git status --short"),
    ("Git", "Recent commits", "git log -10 --oneline"),
    ("Git", "Local branches", "git branch --list"),
];

#[derive(Clone, Copy)]
pub(super) struct EntryRef<'a> {
    pub name: &'a str,
    pub template: &'a str,
    pub group: &'static str,
}

impl EntryRef<'_> {
    pub fn into_owned(self) -> Entry {
        Entry {
            name: self.name.to_owned(),
            template: self.template.to_owned(),
            group: self.group,
        }
    }
}

pub(super) fn entries(saved: &[String]) -> impl Iterator<Item = EntryRef<'_>> {
    BUILT_INS
        .iter()
        .map(|&(group, name, template)| EntryRef {
            name,
            template,
            group,
        })
        .chain(saved.iter().map(|command| EntryRef {
            name: command,
            template: command,
            group: MY_COMMANDS,
        }))
}

/// Normalize the query once and reuse the ASCII search buffer across entries.
pub(super) struct Search {
    query: String,
    scratch: String,
}

impl Search {
    pub fn new(query: &str) -> Self {
        Self {
            query: query.trim().to_lowercase(),
            scratch: String::new(),
        }
    }

    pub fn matches(&mut self, entry: EntryRef<'_>, group: Option<&str>) -> bool {
        if group.is_some_and(|group| entry.group != group) {
            return false;
        }
        if self.query.is_empty() {
            return true;
        }
        self.scratch.clear();
        self.scratch.push_str(entry.name);
        self.scratch.push(' ');
        self.scratch.push_str(entry.template);
        self.scratch.push(' ');
        self.scratch.push_str(entry.group);
        if self.scratch.is_ascii() {
            self.scratch.make_ascii_lowercase();
            self.query
                .split_whitespace()
                .all(|term| self.scratch.contains(term))
        } else {
            let folded = self.scratch.to_lowercase();
            self.query
                .split_whitespace()
                .all(|term| folded.contains(term))
        }
    }
}

static VARIABLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\{\{([a-zA-Z][a-zA-Z0-9_]{0,31})\}\}").expect("valid command parameter grammar")
});

pub(super) fn parameters(template: &str) -> Result<Vec<&str>> {
    ensure!(
        valid_snippet(template),
        "Enter a non-empty, single-line command"
    );
    let mut names = Vec::new();
    let mut end = 0;
    for capture in VARIABLE.captures_iter(template) {
        let full = capture.get(0).expect("whole parameter match");
        let name = capture.get(1).expect("parameter name").as_str();
        ensure!(
            !has_braces(&template[end..full.start()]),
            "Use parameters like {{name}}"
        );
        if !names.contains(&name) {
            names.push(name);
        }
        end = full.end();
    }
    ensure!(
        !has_braces(&template[end..]),
        "Use parameters like {{name}}"
    );
    ensure!(names.len() <= 8, "Use up to eight parameters");
    Ok(names)
}

pub(super) fn expand<'a>(
    template: &str,
    value: impl Fn(&str) -> Option<&'a str>,
) -> Result<String> {
    let names = parameters(template)?;
    for name in names {
        let value = value(name).unwrap_or_default();
        ensure!(
            value.len() <= 255
                && value
                    .as_bytes()
                    .first()
                    .is_some_and(|byte| byte.is_ascii_alphanumeric() || b"._/".contains(byte))
                && value
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"._/:-".contains(&byte)),
            "Enter a value for {name} using letters, digits, dots, underscores, slashes, colons, or hyphens. A value cannot begin with a hyphen."
        );
    }
    let expanded = VARIABLE.replace_all(template, |capture: &regex::Captures<'_>| {
        value(&capture[1]).unwrap_or_default().to_owned()
    });
    ensure!(
        valid_snippet(&expanded),
        "Expanded command exceeds the input limit"
    );
    Ok(expanded.into_owned())
}

pub(super) fn payload_fits(command: &str) -> bool {
    // Check the padded Base64 length without allocating an encoded preview.
    let bytes = command.encode_utf16().count() * 2;
    bytes.div_ceil(3) * 4 <= 30_000
}

pub(super) fn powershell_payload(command: &str) -> String {
    use base64::{Engine, engine::general_purpose::STANDARD};
    STANDARD.encode(
        command
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>(),
    )
}

fn has_braces(text: &str) -> bool {
    text.contains("{{") || text.contains("}}")
}

#[cfg(test)]
#[path = "../../../tests/unit/command_library.rs"]
mod tests;
