//! Transfer history and repeatable upload and download requests.

use super::*;
use crate::terminal_core::ssh::{TransferCancelled, TransferSnapshot};
use std::{
    collections::VecDeque,
    path::Path,
    time::{Duration, Instant},
};

const RECENT_TRANSFERS: usize = 12;

#[derive(Clone)]
pub(super) enum Request {
    Download {
        remote: String,
        name: String,
        destination: PathBuf,
    },
    DownloadFolder {
        parent: String,
        name: String,
        destination: PathBuf,
    },
    Upload {
        sources: Arc<[PathBuf]>,
        remote: String,
    },
    #[cfg(windows)]
    Prepare {
        entry: SftpMenuContext,
        directory: Arc<tempfile::TempDir>,
        destination: PathBuf,
    },
}

enum Destination<'a> {
    Local(&'a Path),
    Remote(&'a str),
}

impl Request {
    fn title(&self) -> String {
        match self {
            Self::Download { name, .. } | Self::DownloadFolder { name, .. } => {
                format!("Download {name}")
            }
            Self::Upload { sources, .. } => match sources.as_ref() {
                [path] => format!(
                    "Upload {}",
                    path.file_name()
                        .unwrap_or(path.as_os_str())
                        .to_string_lossy()
                ),
                _ => format!("Upload {} items", sources.len()),
            },
            #[cfg(windows)]
            Self::Prepare { entry, .. } => format!("Prepare {} for Explorer", entry.name),
        }
    }

    fn destination(&self) -> Destination<'_> {
        match self {
            Self::Download { destination, .. } => Destination::Local(
                destination
                    .parent()
                    .filter(|path| !path.as_os_str().is_empty())
                    .unwrap_or_else(|| Path::new(".")),
            ),
            Self::DownloadFolder { destination, .. } => Destination::Local(destination),
            Self::Upload { remote, .. } => Destination::Remote(remote),
            #[cfg(windows)]
            Self::Prepare { directory, .. } => Destination::Local(directory.path()),
        }
    }

    fn run(
        self,
        connection: &SshConnection,
        progress: &TransferProgress,
        completed: &mut usize,
        saved_bytes: &mut u64,
    ) -> gpui_kit::Result<()> {
        progress.check_cancelled()?;
        let bytes = match self {
            Self::Download {
                remote,
                destination,
                ..
            } => connection.download_with_progress(remote, destination, progress)?,
            Self::DownloadFolder {
                parent,
                name,
                destination,
            } => connection.download_directory_with_progress(
                &parent,
                &name,
                &destination,
                progress,
            )?,
            Self::Upload { sources, remote } => {
                // A retry only processes items this job has not published yet.
                for source in &sources[*completed..] {
                    progress.check_cancelled()?;
                    *saved_bytes += upload_path(connection, source, &remote, progress)?;
                    *completed += 1;
                }
                return Ok(());
            }
            #[cfg(windows)]
            Self::Prepare {
                entry,
                directory,
                destination,
            } => {
                if entry.is_directory {
                    connection.download_directory_with_progress(
                        &entry.directory,
                        &entry.name,
                        directory.path(),
                        progress,
                    )?
                } else {
                    connection.download_with_progress(entry.path, destination, progress)?
                }
            }
        };
        *saved_bytes = bytes;
        *completed = 1;
        Ok(())
    }
}

enum State {
    Running(TransferProgress),
    Completed,
    Cancelled(Option<SharedString>),
    Failed(SharedString),
}

impl State {
    fn label(&self) -> &'static str {
        match self {
            Self::Running(progress) if progress.is_cancel_requested() => "Cancelling…",
            Self::Running(_) => "Transferring",
            Self::Completed => "Completed",
            Self::Cancelled(_) => "Cancelled",
            Self::Failed(_) => "Failed",
        }
    }

    fn retryable(&self) -> bool {
        matches!(self, Self::Cancelled(_) | Self::Failed(_))
    }
}

struct Transfer {
    id: usize,
    request: Request,
    state: State,
    snapshot: TransferSnapshot,
    completed: usize,
    saved_bytes: u64,
    started: Instant,
}

#[derive(Default)]
pub(super) struct Tray {
    open: bool,
    next_id: usize,
    recent: VecDeque<Transfer>,
}

impl Tray {
    fn active(&self) -> Option<&TransferProgress> {
        match &self.recent.front()?.state {
            State::Running(progress) => Some(progress),
            _ => None,
        }
    }

    #[cfg(windows)]
    pub(super) fn clear_prepared(&mut self) {
        self.recent
            .retain(|row| !matches!(row.request, Request::Prepare { .. }));
    }
}

impl Drop for SftpBrowser {
    fn drop(&mut self) {
        if let Some(progress) = self.transfers.active() {
            progress.cancel();
        }
    }
}

impl SftpBrowser {
    pub(super) fn choose_transfer(
        &mut self,
        choice: impl Future<Output = gpui_kit::Result<Option<Request>>> + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        self.task = Some(cx.spawn(async move |browser, cx| {
            let result = choice.await;
            let _ = browser.update(cx, |browser, cx| {
                browser.busy = false;
                match result {
                    Ok(Some(request)) => browser.start_transfer(request, cx),
                    Ok(None) => {
                        browser.apply_pending_directory(cx);
                    }
                    Err(error) => {
                        browser.transfer_result = Some(format!("{error:#}").into());
                        browser.apply_pending_directory(cx);
                    }
                }
                cx.notify();
            });
        }));
    }

    pub(super) fn start_transfer(&mut self, request: Request, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.transfers.next_id += 1;
        let row = Transfer {
            id: self.transfers.next_id,
            request,
            state: State::Running(TransferProgress::default()),
            snapshot: TransferSnapshot::default(),
            completed: 0,
            saved_bytes: 0,
            started: Instant::now(),
        };
        self.run_transfer(row, cx);
    }

    fn retry_transfer(&mut self, id: usize, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(index) = self
            .transfers
            .recent
            .iter()
            .position(|row| row.id == id && row.state.retryable())
        else {
            return;
        };
        let mut row = self
            .transfers
            .recent
            .remove(index)
            .expect("transfer exists");
        row.state = State::Running(TransferProgress::default());
        row.snapshot = TransferSnapshot::default();
        row.started = Instant::now();
        self.run_transfer(row, cx);
    }

    fn cancel_transfer(&self, id: usize, cx: &mut Context<Self>) {
        if let Some(row) = self.transfers.recent.front().filter(|row| row.id == id)
            && let State::Running(progress) = &row.state
        {
            progress.cancel();
            cx.notify();
        }
    }

    fn run_transfer(&mut self, row: Transfer, cx: &mut Context<Self>) {
        let State::Running(progress) = &row.state else {
            return;
        };
        let progress = progress.clone();
        let request = row.request.clone();
        let id = row.id;
        let previous = row.completed;
        let previously_saved = row.saved_bytes;
        #[cfg(windows)]
        if let Request::Prepare {
            entry, destination, ..
        } = &request
        {
            self.pending_download = Some(PendingDownload {
                local: destination.clone(),
                remote: entry.path.clone(),
                drag: None,
            });
        }
        self.transfers.recent.push_front(row);
        self.transfers.recent.truncate(RECENT_TRANSFERS);
        self.transfers.open = true;
        self.busy = true;
        self.status = None;
        self.transfer_result = None;
        cx.notify();

        let timer = cx.background_executor().clone();
        let updates = progress.clone();
        let repaint = cx.spawn(async move |browser, cx| {
            loop {
                timer.timer(Duration::from_millis(100)).await;
                if browser
                    .update(cx, |browser, cx| {
                        let Some(row) = browser
                            .transfers
                            .recent
                            .front_mut()
                            .filter(|row| row.id == id)
                        else {
                            return;
                        };
                        ui::update_if_changed(&mut row.snapshot, updates.snapshot(), || {
                            cx.notify()
                        });
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        let connection = self.connection.clone();
        let job = cx.background_executor().spawn(async move {
            let mut completed = previous;
            let mut saved_bytes = previously_saved;
            let result = request.run(&connection, &progress, &mut completed, &mut saved_bytes);
            (result, completed, saved_bytes, progress.snapshot())
        });
        self.task = Some(cx.spawn(async move |browser, cx| {
            let (result, completed, saved_bytes, snapshot) = job.await;
            drop(repaint);
            let _ = browser.update(cx, |browser, cx| {
                browser.finish_transfer(result, completed, saved_bytes, snapshot, cx);
            });
        }));
    }

    fn finish_transfer(
        &mut self,
        result: gpui_kit::Result<()>,
        completed: usize,
        saved_bytes: u64,
        snapshot: TransferSnapshot,
        cx: &mut Context<Self>,
    ) {
        let Some(row) = self.transfers.recent.front_mut() else {
            return;
        };
        let refresh = completed > row.completed
            && matches!(&row.request, Request::Upload { remote, .. }
            if self.directory.as_ref().is_some_and(|directory| directory.path == *remote));
        row.completed = completed;
        row.saved_bytes = saved_bytes;
        row.snapshot = snapshot;
        let success = result.is_ok();
        row.state = match result {
            Ok(()) => State::Completed,
            Err(error) if error.is::<TransferCancelled>() => {
                State::Cancelled(error.chain().nth(1).map(|_| format!("{error:#}").into()))
            }
            Err(error) => State::Failed(format!("{error:#}").into()),
        };
        self.busy = false;
        #[cfg(windows)]
        if let Some(pending) = self.pending_download.take()
            && success
            && let Some(prepared) = &mut self.prepared_downloads
        {
            prepared.files.push(pending.local.clone());
            prepared
                .sources
                .insert(pending.remote, pending.local.clone());
            if let Some(drag) = pending.drag {
                let directory = prepared.directory.clone();
                self.begin_native_drag(drag, directory, vec![pending.local], cx);
            }
        }
        #[cfg(not(windows))]
        let _ = success;
        if !self.apply_pending_directory(cx)
            && refresh
            && let Some(directory) = &self.directory
        {
            self.load(directory.path.clone(), cx);
        }
        cx.notify();
    }

    fn jump_to_destination(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.transfers.recent.iter().find(|row| row.id == id) else {
            return;
        };
        match row.request.destination() {
            Destination::Local(path) => {
                if path.is_dir() {
                    cx.open_with_system(path);
                } else {
                    ui::toast(
                        window,
                        cx,
                        gpui_kit::component::notification::NotificationType::Error,
                        "The destination folder is unavailable.",
                    );
                }
            }
            Destination::Remote(path) if !self.busy => {
                let path = path.to_owned();
                self.follow_shell = false;
                self.pending_directory = None;
                self.load(path, cx);
            }
            Destination::Remote(_) => {}
        }
    }

    pub(super) fn transfer_tray_toggle(&self, cx: &Context<Self>) -> Button {
        let active = self.transfers.active().is_some();
        ui::button("sftp-transfer-tray-toggle")
            .ghost()
            .xsmall()
            .flex_none()
            .label(if active { "Transfers (1)" } else { "Transfers" })
            .selected(self.transfers.open)
            .on_click(cx.listener(|browser, _, _, cx| {
                browser.transfers.open = !browser.transfers.open;
                cx.notify();
            }))
    }

    pub(super) fn transfer_tray(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        self.transfers.open.then(|| {
            let rows = div()
                .id("sftp-transfer-rows")
                .flex()
                .flex_col()
                .min_h_0()
                .overflow_y_scroll()
                .gap(ui::space::XS)
                .children(
                    self.transfers
                        .recent
                        .iter()
                        .map(|row| self.transfer_row(row, cx)),
                );
            ui::settings_card(cx)
                .id("sftp-transfer-tray")
                .flex()
                .flex_col()
                .max_h(relative(0.38))
                .gap(ui::space::XS)
                .child(div().section_heading(cx).child("Transfers"))
                .when(self.transfers.recent.is_empty(), |tray| {
                    tray.child(ui::helper(cx).child("No transfers yet"))
                })
                .when(!self.transfers.recent.is_empty(), |tray| tray.child(rows))
        })
    }

    fn transfer_row(&self, row: &Transfer, cx: &mut Context<Self>) -> Div {
        use gpui_kit::component::tooltip::Tooltip;

        let id = row.id;
        let (location, location_label, disabled) = match row.request.destination() {
            Destination::Local(path) => (
                path.to_string_lossy().into_owned(),
                "Open in Explorer",
                false,
            ),
            Destination::Remote(path) => (path.to_owned(), "Open remote folder", self.busy),
        };
        let running = matches!(row.state, State::Running(_));
        let snapshot = &row.snapshot;
        let status = match &row.state {
            State::Completed => {
                format!("{} · {}", row.state.label(), display_size(row.saved_bytes))
            }
            State::Running(_) if !snapshot.file.is_empty() => {
                let bytes = display_size(snapshot.file_bytes);
                let current = snapshot.file_size.map_or(bytes.clone(), |size| {
                    format!("{bytes} / {}", display_size(size))
                });
                format!(
                    "{} · {current} · {} copied",
                    row.state.label(),
                    display_size(row.saved_bytes + snapshot.transferred)
                )
            }
            State::Running(progress) if !progress.is_cancel_requested() => {
                "Preparing transfer…".to_owned()
            }
            State::Cancelled(_) | State::Failed(_) if row.completed > 0 => {
                format!("{} · {} items saved", row.state.label(), row.completed)
            }
            _ => row.state.label().to_owned(),
        };
        let state_color = match &row.state {
            State::Completed => cx.theme().success,
            State::Failed(_) => cx.theme().danger,
            _ => cx.theme().muted_foreground,
        };
        let mut controls =
            div().flex().flex_wrap().gap(ui::space::XS).child(
                ui::button(("sftp-transfer-destination", id))
                    .ghost()
                    .xsmall()
                    .label(location_label)
                    .disabled(disabled)
                    .tooltip(location.clone())
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.jump_to_destination(id, window, cx)
                    })),
            );
        match &row.state {
            State::Running(progress) => {
                controls = controls.child(
                    ui::button(("sftp-transfer-cancel", id))
                        .outline()
                        .xsmall()
                        .label("Cancel")
                        .disabled(progress.is_cancel_requested())
                        .on_click(cx.listener(move |view, _, _, cx| view.cancel_transfer(id, cx))),
                );
            }
            state if state.retryable() => {
                controls = controls.child(
                    ui::button(("sftp-transfer-retry", id))
                        .outline()
                        .xsmall()
                        .label("Retry")
                        .disabled(self.busy)
                        .on_click(cx.listener(move |view, _, _, cx| view.retry_transfer(id, cx))),
                );
            }
            _ => {}
        }
        let fraction = snapshot
            .file_size
            .filter(|&size| size > 0)
            .map(|size| (snapshot.file_bytes as f32 / size as f32).clamp(0., 1.));
        let error = match &row.state {
            State::Failed(error) | State::Cancelled(Some(error)) => Some(error.clone()),
            _ => None,
        };
        div()
            .rounded(ui::tokens::CONTROL_RADIUS)
            .bg(cx.theme().background)
            .p(ui::space::XS)
            .flex()
            .flex_col()
            .gap(ui::space::XS)
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .body_text(cx)
                    .child(row.request.title()),
            )
            .child(
                div()
                    .id(("sftp-transfer-location", id))
                    .min_w_0()
                    .truncate()
                    .caption_text()
                    .text_color(cx.theme().muted_foreground)
                    .tooltip({
                        let location = location.clone();
                        move |window, cx| Tooltip::new(location.clone()).build(window, cx)
                    })
                    .child(location),
            )
            .child(
                div()
                    .min_w_0()
                    .caption_text()
                    .text_color(state_color)
                    .child(status),
            )
            .when(running && !snapshot.file.is_empty(), |row_el| {
                let rate = (snapshot.transferred as f64
                    / row.started.elapsed().as_secs_f64().max(0.001))
                    as u64;
                row_el
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .caption_text()
                            .text_color(cx.theme().muted_foreground)
                            .child(snapshot.file.clone()),
                    )
                    .child(ui::helper(cx).caption_text().child(format!(
                        "{} files · {}/s",
                        snapshot.files_completed,
                        display_size(rate)
                    )))
            })
            .when(running, |row_el| {
                row_el.when_some(fraction, |row_el, fraction| {
                    row_el.child(
                        div()
                            .id(("sftp-transfer-progress", id))
                            .role(Role::ProgressIndicator)
                            .aria_label("Current file progress")
                            .aria_min_numeric_value(0.)
                            .aria_max_numeric_value(100.)
                            .aria_numeric_value(f64::from(fraction * 100.))
                            .h(px(4.))
                            .rounded_full()
                            .overflow_hidden()
                            .bg(cx.theme().secondary_active)
                            .child(div().h_full().w(relative(fraction)).bg(cx.theme().ring)),
                    )
                })
            })
            .when_some(error, |row_el, error| {
                row_el.child(
                    div()
                        .id(("sftp-transfer-error", id))
                        .caption_text()
                        .text_color(cx.theme().danger)
                        .truncate()
                        .tooltip({
                            let error = error.clone();
                            move |window, cx| Tooltip::new(error.clone()).build(window, cx)
                        })
                        .child(error),
                )
            })
            .child(controls)
    }
}

#[cfg(all(test, windows))]
impl SftpBrowser {
    pub(super) fn fixture_transfer(&self) -> Option<(usize, &'static str, &str)> {
        let row = self.transfers.recent.front()?;
        Some((row.id, row.state.label(), &row.snapshot.file))
    }

    pub(super) fn fixture_cancel(&self, id: usize, cx: &mut Context<Self>) {
        self.cancel_transfer(id, cx);
    }

    pub(super) fn fixture_retry(&mut self, id: usize, cx: &mut Context<Self>) {
        self.retry_transfer(id, cx);
    }

    pub(super) fn fixture_jump(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.jump_to_destination(id, window, cx);
    }
}
