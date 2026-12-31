use super::remote_child;
use super::sftp_delete::{MAX_DEPTH, MAX_ENTRIES, check_directory, plan_tree};
use anyhow::{Context, Result, ensure};
use russh_sftp::{client::SftpSession, protocol::OpenFlags};
use std::{
    future::Future,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    fs,
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    sync::watch,
    time::timeout,
};

pub(super) const COPY_BUFFER_SIZE: usize = 64 * 1024;

#[derive(Clone)]
pub struct TransferProgress(Arc<Progress>);

struct Progress {
    snapshot: Mutex<TransferSnapshot>,
    cancel: watch::Sender<bool>,
}

impl Default for TransferProgress {
    fn default() -> Self {
        Self(Arc::new(Progress {
            snapshot: Mutex::default(),
            cancel: watch::channel(false).0,
        }))
    }
}

#[derive(Debug)]
pub struct TransferCancelled;

impl std::fmt::Display for TransferCancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Transfer cancelled")
    }
}

impl std::error::Error for TransferCancelled {}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct TransferSnapshot {
    pub file: String,
    pub file_bytes: u64,
    pub file_size: Option<u64>,
    pub transferred: u64,
    pub files_completed: u64,
}

impl TransferProgress {
    pub fn snapshot(&self) -> TransferSnapshot {
        self.0.snapshot.lock().unwrap().clone()
    }

    pub fn cancel(&self) {
        self.0.cancel.send_replace(true);
    }

    pub fn is_cancel_requested(&self) -> bool {
        *self.0.cancel.borrow()
    }

    pub fn check_cancelled(&self) -> Result<()> {
        if self.is_cancel_requested() {
            return Err(TransferCancelled.into());
        }
        Ok(())
    }

    pub(super) async fn interruptible<T>(&self, job: impl Future<Output = Result<T>>) -> Result<T> {
        let mut cancel = self.0.cancel.subscribe();
        tokio::select! {
            biased;
            _ = cancel.wait_for(|requested| *requested) => Err(TransferCancelled.into()),
            result = job => result,
        }
    }

    pub(super) fn begin(&self, file: &str, size: Option<u64>) {
        let mut state = self.0.snapshot.lock().unwrap();
        state.file = file.into();
        state.file_bytes = 0;
        state.file_size = size;
    }

    pub(super) fn complete(&self) {
        self.0.snapshot.lock().unwrap().files_completed += 1;
    }
}

async fn copy_file(
    reader: &mut (impl AsyncRead + Unpin),
    writer: &mut (impl AsyncWrite + Unpin),
    buffer: &mut [u8],
    progress: &TransferProgress,
) -> Result<u64> {
    let mut bytes = 0;
    loop {
        let count = reader.read(buffer).await?;
        if count == 0 {
            return Ok(bytes);
        }
        writer.write_all(&buffer[..count]).await?;
        bytes += count as u64;
        let mut state = progress.0.snapshot.lock().unwrap();
        state.file_bytes = bytes;
        state.transferred += count as u64;
    }
}

pub(super) async fn upload_file(
    session: &SftpSession,
    directory: &str,
    remote: &str,
    reader: fs::File,
    buffer: &mut [u8],
    progress: &TransferProgress,
) -> Result<u64> {
    progress.check_cancelled()?;
    let staged = staging_path(directory)?;
    let writer = open_upload(session, &staged).await?;
    let result = async {
        let bytes = write_upload(writer, reader, remote, buffer, progress).await?;
        progress.check_cancelled()?;
        session
            .rename(&staged, remote)
            .await
            .context("Publishing SFTP upload")?;
        progress.complete();
        Ok(bytes)
    }
    .await;
    if result.is_err() {
        return with_upload_cleanup(session, result, vec![(staged, false)]).await;
    }
    result
}

async fn open_upload(session: &SftpSession, path: &str) -> Result<russh_sftp::client::fs::File> {
    Ok(session
        .open_with_flags(
            path,
            OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE,
        )
        .await?)
}

async fn write_upload(
    mut writer: russh_sftp::client::fs::File,
    mut reader: fs::File,
    remote: &str,
    buffer: &mut [u8],
    progress: &TransferProgress,
) -> Result<u64> {
    let size = reader.metadata().await?.len();
    progress.begin(remote, Some(size));
    let result = progress
        .interruptible(copy_file(&mut reader, &mut writer, buffer, progress))
        .await;
    if result.is_err() {
        // Let the server drain writes to the staging handle before deleting it.
        let _ = timeout(Duration::from_secs(2), writer.close()).await;
    } else {
        progress
            .interruptible(async { Ok(writer.close().await?) })
            .await?;
    }
    let bytes = result?;
    Ok(bytes)
}

fn staging_path(directory: &str) -> Result<String> {
    remote_child(
        directory,
        &format!(".relay-transfer-{:032x}", rand::random::<u128>()),
    )
}

async fn with_upload_cleanup<T>(
    session: &SftpSession,
    result: Result<T>,
    created: Vec<(String, bool)>,
) -> Result<T> {
    let cleanup = timeout(Duration::from_secs(5), async {
        let mut failure = None;
        // Remove only paths this operation created, starting with the deepest entries.
        for (path, directory) in created.into_iter().rev() {
            let removed = async {
                let (parent, _) = path
                    .rsplit_once('/')
                    .context("Missing upload staging folder")?;
                check_directory(session, if parent.is_empty() { "/" } else { parent }).await?;
                if directory {
                    session.remove_dir(&path).await?;
                } else {
                    session.remove_file(&path).await?;
                }
                Ok::<_, anyhow::Error>(())
            }
            .await;
            if let Err(error) = removed {
                failure.get_or_insert_with(|| format!("{path}: {error}"));
            }
        }
        failure
    })
    .await;
    match cleanup {
        Ok(None) => result,
        Ok(Some(error)) => {
            result.context(format!("Could not remove temporary SFTP upload {error}"))
        }
        Err(_) => result.context("Removing temporary SFTP upload timed out"),
    }
}

pub(super) async fn download_file(
    session: &SftpSession,
    remote: &str,
    size: Option<u64>,
    destination: &Path,
    buffer: &mut [u8],
    progress: &TransferProgress,
) -> Result<u64> {
    progress.check_cancelled()?;
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let staged = tempfile::NamedTempFile::new_in(parent)?;
    let mut reader = progress
        .interruptible(async { Ok(session.open(remote).await?) })
        .await?;
    let mut writer = fs::File::from_std(staged.reopen()?);
    progress.begin(remote, size);
    let bytes = progress
        .interruptible(async {
            let bytes = copy_file(&mut reader, &mut writer, buffer, progress).await?;
            writer.flush().await?;
            reader.close().await?;
            Ok(bytes)
        })
        .await?;
    drop(writer);
    progress.check_cancelled()?;
    staged.persist_noclobber(destination)?;
    progress.complete();
    Ok(bytes)
}

pub(super) async fn upload_tree(
    session: &SftpSession,
    source: &Path,
    target: &str,
    progress: &TransferProgress,
) -> Result<u64> {
    let root = remote_child(target, filename(source)?)?;
    let mut pending = vec![(source.to_owned(), root.clone(), 0)];
    let mut plan = Vec::new();
    while let Some((local, remote, depth)) = pending.pop() {
        progress.check_cancelled()?;
        let directory = local_kind(&local).await?;
        ensure!(depth != 0 || directory, "Select a local folder");
        if directory {
            let mut entries = fs::read_dir(&local).await?;
            while let Some(entry) = entries.next_entry().await? {
                progress.check_cancelled()?;
                ensure!(
                    depth < MAX_DEPTH && plan.len() + pending.len() + 1 < MAX_ENTRIES,
                    "SFTP tree exceeds {MAX_ENTRIES} entries or {MAX_DEPTH} levels"
                );
                let path = entry.path();
                let child = remote_child(&remote, filename(&path)?)?;
                pending.push((path, child, depth + 1));
            }
        }
        plan.push((local, remote, directory));
    }

    progress.check_cancelled()?;
    let staged = staging_path(target)?;
    session
        .create_dir(&staged)
        .await
        .context("Creating temporary SFTP folder")?;
    let mut created = vec![(staged.clone(), true)];
    let result = async {
        let mut bytes = 0;
        let mut buffer = vec![0; COPY_BUFFER_SIZE];
        for (local, remote, directory) in plan.into_iter().skip(1) {
            progress.check_cancelled()?;
            ensure!(
                local_kind(&local).await? == directory,
                "Local entry changed type"
            );
            let relative = remote
                .strip_prefix(&root)
                .context("SFTP entry is outside the selected folder")?;
            let path = format!("{staged}{relative}");
            if directory {
                session
                    .create_dir(&path)
                    .await
                    .with_context(|| format!("Creating {remote}"))?;
                created.push((path, true));
            } else {
                let reader = fs::File::open(&local).await?;
                let writer = open_upload(session, &path).await?;
                created.push((path, false));
                bytes += write_upload(writer, reader, &remote, &mut buffer, progress).await?;
                progress.complete();
            }
        }
        progress.check_cancelled()?;
        session
            .rename(&staged, &root)
            .await
            .context("Publishing SFTP folder upload")?;
        Ok(bytes)
    }
    .await;
    if result.is_err() {
        return with_upload_cleanup(session, result, created).await;
    }
    result
}

pub(super) async fn download_tree(
    session: &SftpSession,
    parent: &str,
    name: &str,
    local: &Path,
    progress: &TransferProgress,
) -> Result<u64> {
    let plan = progress
        .interruptible(plan_tree(session, parent, name))
        .await?;
    let root = &plan[0].path;
    let name = local_name(name)?;
    let destination = local.join(name);
    ensure!(
        !destination.try_exists()?,
        "The destination folder already exists"
    );
    let work = tempfile::tempdir_in(local)?;
    let local_root = work.path().join(name);
    let prefix = format!("{root}/");
    let mut paths = Vec::new();
    for entry in plan.iter().filter(|entry| entry.directory || entry.file) {
        let mut target = local_root.clone();
        if entry.path != *root {
            for component in entry
                .path
                .strip_prefix(&prefix)
                .context("SFTP entry is outside the selected folder")?
                .split('/')
            {
                target.push(local_name(component)?);
            }
        }
        paths.push((entry, target));
    }

    let mut bytes = 0;
    let mut buffer = vec![0; COPY_BUFFER_SIZE];
    for (entry, target) in paths {
        progress.check_cancelled()?;
        if entry.directory {
            progress
                .interruptible(check_directory(session, &entry.path))
                .await?;
            fs::create_dir(&target)
                .await
                .with_context(|| format!("Creating {}", target.display()))?;
        } else {
            let parent = entry
                .path
                .rsplit_once('/')
                .map(|(path, _)| path)
                .context("Missing remote parent")?;
            let size = progress
                .interruptible(async {
                    check_directory(session, if parent.is_empty() { "/" } else { parent }).await?;
                    let metadata = session.symlink_metadata(&entry.path).await?;
                    ensure!(
                        metadata.file_type().is_file() && !metadata.is_symlink(),
                        "Remote file changed type"
                    );
                    let canonical = session.canonicalize(&entry.path).await?;
                    ensure!(
                        canonical.as_bytes() == entry.path.as_bytes(),
                        "Remote file changed path"
                    );
                    Ok(metadata.size)
                })
                .await?;
            bytes +=
                download_file(session, &entry.path, size, &target, &mut buffer, progress).await?;
        }
    }
    progress.check_cancelled()?;
    publish_directory(&local_root, &destination)?;
    Ok(bytes)
}

#[cfg(windows)]
fn publish_directory(source: &Path, destination: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileW;

    let source: Vec<_> = source
        .canonicalize()?
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect();
    let parent = destination
        .parent()
        .context("Missing local destination directory")?
        .canonicalize()?;
    let target: Vec<_> = parent
        .join(
            destination
                .file_name()
                .context("Missing local folder name")?,
        )
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect();
    // SAFETY: Both paths are alive and null-terminated. MoveFileW refuses an existing destination.
    if unsafe { MoveFileW(source.as_ptr(), target.as_ptr()) } == 0 {
        return Err(std::io::Error::last_os_error()).context("Publishing SFTP folder download");
    }
    Ok(())
}

#[cfg(not(windows))]
fn publish_directory(source: &Path, destination: &Path) -> Result<()> {
    // Reserve the destination exclusively. Hard-linking files from the staging tree
    // preserves that same no-replacement rule for each entry.
    std::fs::create_dir(destination)?;
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        let target = destination.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            publish_directory(&entry.path(), &target)?;
        } else {
            std::fs::hard_link(entry.path(), target)?;
        }
    }
    Ok(())
}

fn filename(path: &Path) -> Result<&str> {
    path.file_name()
        .and_then(|name| name.to_str())
        .context("SFTP requires UTF-8 names")
}

pub fn local_name(name: &str) -> Result<&str> {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    ensure!(
        !name.is_empty()
            && !name.ends_with(['.', ' '])
            && !name.contains(['/', '\\', ':', '<', '>', '"', '|', '?', '*'])
            && !name.chars().any(char::is_control)
            && !matches!(
                stem.as_str(),
                "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
            )
            && !stem
                .strip_prefix("COM")
                .or_else(|| stem.strip_prefix("LPT"))
                .is_some_and(|number| matches!(
                    number,
                    "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )),
        "Cannot save SFTP entry {name:?} as a local file name"
    );
    Ok(name)
}

async fn local_kind(path: &Path) -> Result<bool> {
    let metadata = fs::symlink_metadata(path).await?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            metadata.file_attributes() & 0x400 == 0,
            "Folder upload cannot follow Windows reparse points"
        );
    }
    ensure!(
        metadata.is_dir() || metadata.is_file(),
        "Folder upload requires regular files and directories"
    );
    Ok(metadata.is_dir())
}

#[cfg(test)]
#[path = "../../../../tests/unit/sftp_transfer.rs"]
mod tests;
