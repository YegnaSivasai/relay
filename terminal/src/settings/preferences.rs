//! Shared JSON preference reads and atomic writes.

use crate::*;
use serde_json::{Map, Value};
use std::{fs, io, path::Path};

const SETTINGS: &[&str] = &[
    COMPACT_MODE_PREFERENCE,
    MOTION_PREFERENCE,
    TERMINAL_THEME_PREFERENCE,
    TAB_ANIMATION_PREFERENCE,
    "terminal-font.json",
    "terminal-font-size.json",
    "terminal-layout.json",
    "startup-profile.json",
    "session-logging.json",
    "ssh-session.json",
    "wave-settings.json",
    "kubectl-executable.json",
    "kubeconfig-files.json",
    "hide-empty-default-folder.json",
];
const STATE: &[&str] = &[
    SETTINGS_SIDEBAR_PREFERENCE,
    "recent-profiles.json",
    "command-tabs.json",
    "command-library-layout.json",
    "kubernetes-view.json",
    "connection-folder-visibility.json",
    "hide-empty-connection-folders.json",
];

fn document(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_str()?;
    if SETTINGS.contains(&name) {
        Some(path.with_file_name("settings.json"))
    } else if STATE.contains(&name) {
        Some(path.with_file_name("state.json"))
    } else {
        None
    }
}

fn load_document(path: &Path) -> gpui_kit::Result<Map<String, Value>> {
    match fs::read(path) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Map::new()),
        Err(e) => Err(e.into()),
    }
}

// Serialize read-modify-write across windows and processes, even when the
// destination itself is replaced by an atomic rename.
fn lock_profile(directory: &Path) -> io::Result<fs::File> {
    fs::create_dir_all(directory)?;
    let file = fs::File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(directory.join(".preferences.lock"))?;
    file.lock()?;
    Ok(file)
}

fn save_document(path: &Path, values: &Map<String, Value>) -> gpui_kit::Result<()> {
    if path.try_exists()? {
        let backup = path.with_extension("json.bak");
        let mut file = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
        io::copy(&mut fs::File::open(path)?, file.as_file_mut())?;
        file.as_file().sync_all()?;
        file.persist(backup)?;
    }
    atomic_write(path, values)
}

pub(crate) fn migrate_preferences(directory: &Path) -> gpui_kit::Result<()> {
    if !directory.try_exists()? {
        return Ok(());
    }
    let _lock = lock_profile(directory)?;
    for names in [SETTINGS, STATE] {
        let path = document(&directory.join(names[0])).unwrap();
        let mut values = match load_document(&path) {
            Ok(values) => values,
            Err(error) => {
                eprintln!("Could not migrate {}: {error}", path.display());
                continue;
            }
        };
        let mut imported = Vec::new();
        for name in names {
            let source = directory.join(name);
            if !source.is_file() {
                continue;
            }
            let key = source.file_stem().unwrap().to_str().unwrap();
            let bytes = fs::read(&source)?;
            let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
                continue;
            };
            if let Some(existing) = values.get(key) {
                if existing != &value {
                    continue;
                }
            } else {
                values.insert(key.to_owned(), value);
            }
            imported.push(source);
        }
        if !imported.is_empty() {
            save_document(&path, &values)?;
            let archive = directory.join("legacy-preferences");
            fs::create_dir_all(&archive)?;
            for source in imported {
                let dest = archive.join(source.file_name().unwrap());
                if !dest.try_exists()? {
                    fs::rename(source, dest)?;
                }
            }
        }
    }
    Ok(())
}

pub(crate) const COMPACT_MODE_PREFERENCE: &str = "compact-mode.json";
pub(crate) const MOTION_PREFERENCE: &str = "reduce-motion.json";
pub(crate) const TERMINAL_THEME_PREFERENCE: &str = "terminal-theme.json";
pub(crate) const TAB_ANIMATION_PREFERENCE: &str = "tab-animation.json";
pub(crate) const SETTINGS_SIDEBAR_PREFERENCE: &str = "settings-sidebar-width.json";
pub(crate) const SETTINGS_SIDEBAR_MIN: f32 = 256.;
pub(crate) const SETTINGS_SIDEBAR_MAX: f32 = 380.;

pub(crate) fn load_settings_sidebar_width(path: Option<&std::path::Path>) -> Pixels {
    let width = path
        .and_then(|path| read_json::<Option<f32>>(path).ok().flatten())
        .unwrap_or(SETTINGS_SIDEBAR_MIN);
    px(width.clamp(SETTINGS_SIDEBAR_MIN, SETTINGS_SIDEBAR_MAX))
}

pub(crate) fn save_settings_sidebar_width(
    path: &std::path::Path,
    width: Pixels,
) -> gpui_kit::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    write_json(path, &f32::from(width))
}

pub(crate) fn preference_path(file: &str) -> gpui_kit::Result<PathBuf> {
    Ok(storage::directory()?.join(file))
}

pub(crate) fn read_json<T: serde::de::DeserializeOwned + Default>(
    path: &std::path::Path,
) -> gpui_kit::Result<T> {
    if let Some(file) = document(path) {
        let mut values = load_document(&file)?;
        if let Some(value) = values.remove(path.file_stem().unwrap().to_str().unwrap()) {
            return Ok(serde_json::from_value(value)?);
        }
    }
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(serde_json::from_str(&text)?),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(error) => Err(error.into()),
    }
}

pub(crate) fn write_json(
    path: &std::path::Path,
    state: &impl serde::Serialize,
) -> gpui_kit::Result<()> {
    if let Some(file) = document(path) {
        let _lock = lock_profile(file.parent().unwrap())?;
        let mut values = load_document(&file)?;
        values.insert(
            path.file_stem().unwrap().to_str().unwrap().to_owned(),
            serde_json::to_value(state)?,
        );
        return save_document(&file, &values);
    }
    atomic_write(path, state)
}

fn atomic_write(path: &Path, state: &impl serde::Serialize) -> gpui_kit::Result<()> {
    let parent = path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    {
        use std::io::{BufWriter, Write};
        let mut writer = BufWriter::new(file.as_file_mut());
        serde_json::to_writer_pretty(&mut writer, state)?;
        writer.flush()?;
    }
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

#[cfg(test)]
#[path = "../../../tests/unit/preferences.rs"]
mod tests;
