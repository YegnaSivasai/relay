use std::{path::Path, process::Command};

fn git(args: &[&str]) -> Option<String> {
    let output = Command::new("git").args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8(output.stdout).ok()?;
    Some(stdout.trim().to_owned())
}

fn embed_git_commit() {
    let Some(commit) = git(&["rev-parse", "--short=8", "HEAD"]) else {
        return;
    };
    if commit.len() < 8 || !commit.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return;
    }
    println!("cargo:rustc-env=RELAY_GIT_COMMIT={commit}");

    // Track both checkout changes and commits made on the current branch.
    let branch = git(&["symbolic-ref", "--quiet", "HEAD"]);
    for name in ["HEAD", "packed-refs"].into_iter().chain(branch.as_deref()) {
        if let Some(path) = git(&["rev-parse", "--path-format=absolute", "--git-path", name]) {
            let path = Path::new(&path);
            if path.is_file() {
                println!("cargo:rerun-if-changed={}", path.display());
            } else if branch.as_deref() == Some(name)
                && let Some(parent) = path.parent().filter(|parent| parent.is_dir())
            {
                // A new commit on a packed branch creates a loose ref.
                println!("cargo:rerun-if-changed={}", parent.display());
            }
        }
    }
}

fn main() {
    embed_git_commit();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
            // A dock renders the terminal and SFTP together on the Windows UI thread.
            println!("cargo:rustc-link-arg=/STACK:8388608");
        }
        println!("cargo:rerun-if-changed=relay.rc");
        println!("cargo:rerun-if-changed=assets/relay.ico");
        embed_resource::compile("relay.rc", embed_resource::NONE)
            .manifest_required()
            .expect("embed Relay's Windows icon");
    }
}
