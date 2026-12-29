use super::*;

#[test]
#[ignore = "requires permission to write to an isolated HKCU registry subtree"]
fn explorer_registers_by_default_and_honors_opt_out_on_reload() -> io::Result<()> {
    let unique = tempfile::tempdir()?;
    let name = unique.path().file_name().unwrap().to_string_lossy();
    let path = format!(r"Software\RelayTests\{name}");
    let user = RegKey::predef(HKEY_CURRENT_USER);
    struct Cleanup<'a>(&'a RegKey, &'a str);
    impl Drop for Cleanup<'_> {
        fn drop(&mut self) {
            let _ = self.0.delete_subkey_all(self.1);
        }
    }
    let cleanup = Cleanup(&user, &path);
    let (root, _) = user.create_subkey(&path)?;
    let result = (|| {
        let executable = Path::new(r"C:\Program Files\Relay\relay.exe");
        assert!(!registered(&root, executable)?);
        assert!(apply_preference(&root, executable)?);
        assert!(registered(&root, executable)?);
        for (verb, placeholder) in VERBS {
            let key = root.open_subkey(verb)?.open_subkey("command")?;
            assert_eq!(
                key.get_value::<OsString, _>("")?,
                OsString::from(format!(
                    r#""C:\Program Files\Relay\relay.exe" --directory "{placeholder}\.""#
                ))
            );
        }
        assert!(!apply_preference(&root, executable)?);
        save_preference(&root, executable, false)?;
        drop(root);
        let root = user.open_subkey(&path)?;
        assert!(!apply_preference(&root, executable)?);
        assert!(!registered(&root, executable)?);
        Ok::<_, io::Error>(())
    })();
    drop(cleanup);
    result
}

#[test]
#[ignore = "requires the built Windows release and an interactive desktop"]
fn windows_explorer_folder_launch_uses_the_requested_directory() -> anyhow::Result<()> {
    use std::os::windows::process::CommandExt as _;

    let executable = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../target/release/relay.exe")
        .canonicalize()?;
    let directory = tempfile::tempdir()?;
    let label = "Relay Explorer Smoke Folder";
    let folder = directory.path().join(label);
    std::fs::create_dir(&folder)?;
    let args = command(&executable, &folder.to_string_lossy());
    let args = args.to_string_lossy();
    let args = args
        .strip_prefix(&format!("\"{}\"", executable.display()))
        .unwrap();
    let output = std::process::Command::new(&executable)
        .raw_arg(args.trim_start())
        .arg("--workspace-smoke")
        .env("RELAY_EXPLORER_SMOKE_FOLDER", label)
        .output()?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    anyhow::ensure!(
        output.status.success() && stdout.contains("GPUI Explorer folder opened in the shell"),
        "Folder launch failed:\n{stdout}{stderr}"
    );
    Ok(())
}
