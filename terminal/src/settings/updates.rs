use super::toolbox::network::{capture, system_command};
use anyhow::{Context as _, Result, ensure};
use semver::Version;
use serde::Deserialize;

pub(super) const REPOSITORY: &str = "https://github.com/YegnaSivasai/relay";

fn tagged_version() -> Option<&'static str> {
    option_env!("RELAY_RELEASE_TAG")
        .and_then(|tag| tag.strip_prefix('v'))
        .filter(|version| !version.is_empty())
}

pub(super) fn installed_version() -> &'static str {
    tagged_version().unwrap_or(env!("CARGO_PKG_VERSION"))
}

pub(super) fn release_channel() -> &'static str {
    if tagged_version().is_some() {
        "Stable"
    } else {
        "Local"
    }
}

pub(super) fn architecture() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "ARM64",
        architecture => architecture,
    }
}

pub(super) struct Update {
    pub version: Version,
    pub url: String,
    pub direct_download: bool,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
}

pub(super) fn check() -> Result<Option<Update>> {
    let mut command = system_command("curl.exe")?;
    command.args([
        "-q",
        "--silent",
        "--show-error",
        "--fail",
        "--max-time",
        "15",
        "--connect-timeout",
        "5",
        "--proto",
        "=https",
        "--user-agent",
        "Relay",
        "--header",
        "Accept: application/vnd.github+json",
        "https://api.github.com/repos/YegnaSivasai/relay/releases/latest",
    ]);
    let response = capture(command, None, None)?;
    compare(&response, installed_version(), architecture())
}

fn compare(response: &str, installed: &str, architecture: &str) -> Result<Option<Update>> {
    let release: Release = serde_json::from_str(response).context("Invalid release response")?;
    let version = Version::parse(release.tag_name.trim_start_matches('v'))
        .context("Invalid release version")?;
    ensure!(version.pre.is_empty(), "Expected a stable release");
    let installed = Version::parse(installed).context("Invalid installed version")?;
    if !version.cmp_precedence(&installed).is_gt() {
        return Ok(None);
    }
    let tag = release.tag_name;
    let asset = format!(
        "relay-windows-{}-{tag}.exe",
        architecture.to_ascii_lowercase()
    );
    let direct_download = release.assets.iter().any(|entry| entry.name == asset);
    let url = if direct_download {
        format!("{REPOSITORY}/releases/download/{tag}/{asset}")
    } else {
        format!("{REPOSITORY}/releases/tag/{tag}")
    };
    Ok(Some(Update {
        version,
        url,
        direct_download,
    }))
}

#[cfg(test)]
#[path = "../../../tests/unit/settings_updates.rs"]
mod tests;
