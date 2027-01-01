use std::{io, path::PathBuf};

pub fn directory() -> io::Result<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(|directory| PathBuf::from(directory).join("Relay"))
        .ok_or_else(|| io::Error::other("Windows local application data path is unavailable"))
}

pub fn migrate() -> io::Result<()> {
    let current = directory()?;
    migrate_preferences(&current);
    Ok(())
}

fn migrate_preferences(directory: &std::path::Path) {
    if let Err(error) = crate::preferences::migrate_preferences(directory) {
        eprintln!("Preference migration failed: {error}");
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/storage.rs"]
mod tests;
