//! Per-user File Explorer shell verbs.

use std::{ffi::OsString, io, path::Path};
use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

const VERBS: [(&str, &str); 2] = [
    (r"Software\Classes\Directory\shell\Relay", "%1"),
    (r"Software\Classes\Directory\Background\shell\Relay", "%V"),
];

fn command(executable: &Path, placeholder: &str) -> OsString {
    let mut command = OsString::from("\"");
    command.push(executable);
    // The dot keeps a drive root's trailing backslash away from the closing quote.
    command.push(format!("\" --directory \"{placeholder}\\.\""));
    command
}

pub(crate) fn enabled() -> io::Result<bool> {
    let executable = std::env::current_exe()?;
    registered(&RegKey::predef(HKEY_CURRENT_USER), &executable)
}

fn registered(user: &RegKey, executable: &Path) -> io::Result<bool> {
    for (key, placeholder) in VERBS {
        match user
            .open_subkey(format!(r"{key}\command"))
            .and_then(|key| key.get_value::<OsString, _>(""))
        {
            Ok(value) if value == command(executable, placeholder) => {}
            Ok(_) => return Ok(false),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error),
        }
    }
    Ok(true)
}

const PREFERENCE: &str = r"Software\Relay";
const OPEN_WITH: &str = "OpenWithRelay";

pub(crate) fn apply_default() -> io::Result<()> {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    if apply_preference(&user, &std::env::current_exe()?)? {
        notify_explorer();
    }
    Ok(())
}

fn apply_preference(user: &RegKey, executable: &Path) -> io::Result<bool> {
    let wanted = match user
        .open_subkey(PREFERENCE)
        .and_then(|key| key.get_value::<u32, _>(OPEN_WITH))
    {
        Ok(value) => value != 0,
        Err(error) if error.kind() == io::ErrorKind::NotFound => true,
        Err(error) => return Err(error),
    };
    if wanted && !registered(user, executable)? {
        register(user, executable, true)?;
        return Ok(true);
    }
    Ok(false)
}

pub(crate) fn set_enabled(enabled: bool) -> io::Result<()> {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    save_preference(&user, &std::env::current_exe()?, enabled)?;
    notify_explorer();
    Ok(())
}

fn save_preference(user: &RegKey, executable: &Path, enabled: bool) -> io::Result<()> {
    let (settings, _) = user.create_subkey(PREFERENCE)?;
    register(user, executable, enabled)?;
    settings.set_value(OPEN_WITH, &u32::from(enabled))
}

fn register(user: &RegKey, executable: &Path, enabled: bool) -> io::Result<()> {
    if enabled {
        let mut icon = OsString::from("\"");
        icon.push(executable);
        icon.push("\",0");
        for (key, placeholder) in VERBS {
            let (verb, _) = user.create_subkey(key)?;
            let (subkey, _) = verb.create_subkey("command")?;
            subkey.set_value("", &command(executable, placeholder))?;
            verb.set_value("", &"Open with Relay")?;
            verb.set_value("Icon", &icon)?;
        }
    } else {
        for (key, _) in VERBS {
            if let Err(error) = user.delete_subkey_all(key)
                && error.kind() != io::ErrorKind::NotFound
            {
                return Err(error);
            }
        }
    }
    Ok(())
}

fn notify_explorer() {
    // SAFETY: an association-change notification takes no item pointers.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

#[cfg(test)]
#[path = "../../../tests/unit/explorer.rs"]
mod tests;
