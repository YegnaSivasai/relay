use crate::terminal_core::{Size, Viewport};
use crate::{
    Profile, Profiles, Transport, Workspace, app, sftp_browser,
    terminal_element::Frame,
    workspace_smoke::{active_terminal, drag_divider, painted},
};
use anyhow::{Context as _, Result, bail, ensure};
use base64::Engine as _;
use gpui_kit::base::Placement;
use gpui_kit::{
    App, AsyncWindowContext, Bounds, Entity, EntityId, Focusable, Global, KeyDownEvent, Keystroke,
    Pixels, PlatformInput, Window, point, px,
};
use sftp_browser::gui_test::{
    LoopbackSftp, benchmark_directory_ready, benchmark_transfer_state, load_benchmark_directory,
    queue_benchmark_upload,
};
use std::{
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const SAMPLES: usize = 40;
const UPLOAD_BYTES: usize = 24 * 1024 * 1024;
const UPLOAD_BYTE: u8 = 0x5a;

pub(crate) struct Benchmark {
    outcome: Rc<RefCell<Option<Result<()>>>>,
    directory: tempfile::TempDir,
    server: LoopbackSftp,
}

#[test]
#[ignore = "release benchmark requiring an interactive Windows desktop"]
fn windows_mixed_workload_benchmark() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let server = LoopbackSftp::start(directory.path(), false, Duration::from_millis(20))?;
    std::fs::write(
        directory.path().join("drop.txt"),
        vec![UPLOAD_BYTE; UPLOAD_BYTES],
    )?;
    let outcome = Rc::new(RefCell::new(None));
    app::run_mixed_workload(Benchmark {
        outcome: outcome.clone(),
        directory,
        server,
    });
    outcome
        .take()
        .context("Relay quit before reporting the benchmark result")?
}

impl Benchmark {
    pub(crate) fn configure_profile(&self, profile: &mut Profile) {
        profile.cwd = Some(self.directory.path().to_owned());
    }

    pub(crate) fn start(self, workspace: Entity<Workspace>, window: &mut Window, cx: &mut App) {
        cx.set_global(PaintProbe::default());
        window
            .spawn(cx, async move |cx| {
                let result = self.run(&workspace, cx).await;
                self.outcome.replace(Some(result));
                let _ = cx.update(|_, cx| cx.quit());
            })
            .detach();
    }

    async fn run(&self, workspace: &Entity<Workspace>, cx: &mut AsyncWindowContext) -> Result<()> {
        let root = self.directory.path();
        let gate = root.join("stream");
        let (input, stream, ssh) = cx.update(|window, cx| {
            let input =
                active_terminal(workspace.read(cx), window, cx).context("missing input pane")?;
            let mut local = Profiles::default().default_profile().clone();
            local.env.insert("PROMPT".into(), "$G".into());
            self.configure_profile(&mut local);
            let mut stream_profile = local.clone();
            stream_profile.name = "Log stream".into();
            // Keep the same process and viewport between phases. Only the output gate changes.
            let script = r#"
$root = $env:RELAY_BENCH_ROOT
$gate = [IO.Path]::Combine($root, 'stream')
$esc = [char]27
$batch = [Text.StringBuilder]::new()
$line = 0
[Console]::WriteLine('Log fixture ready')
while ([IO.Directory]::Exists($root)) {
    if ([IO.File]::Exists($gate)) {
        [void]$batch.Clear()
        for ($i = 0; $i -lt 96; $i++) {
            [void]$batch.Append("${esc}[32mINFO${esc}[0m $line ${esc}[36mworker=relay${esc}[0m status=200`r`n")
            $line++
        }
        [Console]::Write($batch.ToString())
    }
    [Threading.Thread]::Sleep(10)
}
"#;
            let script = base64::engine::general_purpose::STANDARD.encode(
                script
                    .encode_utf16()
                    .flat_map(u16::to_le_bytes)
                    .collect::<Vec<_>>(),
            );
            stream_profile.env.insert(
                "RELAY_BENCH_ROOT".into(),
                root.to_string_lossy().into_owned(),
            );
            stream_profile.transport = Transport::Local {
                command: "powershell.exe".into(),
                args: [
                    "-NoLogo".into(),
                    "-NoProfile".into(),
                    "-EncodedCommand".into(),
                    script,
                ]
                .into(),
            };
            workspace.update(cx, |view, cx| {
                view.open(stream_profile, Some(Placement::Right), window, cx)
            });
            let stream =
                active_terminal(workspace.read(cx), window, cx).context("missing stream pane")?;
            ensure!(input != stream, "log stream must occupy a separate pane");
            let mut remote = self.server.profile(local.clone());
            remote.name = "Loopback SFTP".into();
            workspace.update(cx, |view, cx| view.new_tab(remote, false, window, cx));
            let ssh =
                active_terminal(workspace.read(cx), window, cx).context("missing SSH pane")?;
            workspace.update(cx, |view, cx| {
                for index in 3..=10 {
                    local.name = format!("Local {index}");
                    view.new_tab(local.clone(), false, window, cx);
                }
                view.select_tab(1, window, cx);
            });
            let dimensions = window.viewport_size();
            println!(
                "10 tabs, {} × {} logical pixels, scale {:.2}, {SAMPLES} iterations per phase",
                f32::from(dimensions.width),
                f32::from(dimensions.height),
                window.scale_factor()
            );
            Ok::<_, anyhow::Error>((input, stream, ssh))
        })??;
        let browser = until(cx, "SSH shell connected", |window, cx| {
            ssh.update(cx, |view, cx| view.benchmark_sftp(window, cx))
        })
        .await?;
        until(cx, "initial SFTP listing settled", |_, cx| {
            browser.update(cx, load_benchmark_directory).then_some(())
        })
        .await?;
        until(cx, "SFTP fixture directory loaded", |_, cx| {
            benchmark_directory_ready(browser.read(cx)).then_some(())
        })
        .await?;
        let [input_grid, stream_grid, ssh_grid] = cx.update(|window, cx| {
            ssh.focus_handle(cx).focus(window, cx);
            workspace.update(cx, |view, cx| view.select_tab(0, window, cx));
            input.focus_handle(cx).focus(window, cx);
            [&input, &stream, &ssh].map(|terminal| terminal.read(cx).benchmark_grid())
        })?;
        until(cx, "split shells painted", |_, cx| {
            let probe = cx.global::<PaintProbe>();
            let input = probe.grid(input_grid)?;
            let stream = probe.grid(stream_grid)?;
            (input.cursor.is_some_and(|(_, col, _)| col > 0) && stream.content_revision > 0)
                .then_some(())
        })
        .await?;
        painted(cx).await?;

        let input_grid_and_stream = [input_grid, stream_grid];
        for (label, output, transfer) in [
            ("idle", false, false),
            ("output only", true, false),
            ("SFTP only", false, true),
            ("output + SFTP", true, true),
        ] {
            let starting_revision = cx.update(|_, cx| {
                cx.global::<PaintProbe>()
                    .grid(stream_grid)
                    .unwrap()
                    .content_revision
            })?;
            if output {
                std::fs::write(&gate, [])?;
                until(cx, "log output reached the grid", |_, cx| {
                    (cx.global::<PaintProbe>()
                        .grid(stream_grid)?
                        .content_revision
                        != starting_revision)
                        .then_some(())
                })
                .await?;
            }
            if transfer {
                cx.update(|_, cx| {
                    browser.update(cx, |view, cx| {
                        queue_benchmark_upload(view, root.join("drop.txt"), cx);
                    })
                })?;
                until(cx, "SFTP upload started", |_, _| {
                    (self.server.received_bytes() > 0).then_some(())
                })
                .await?;
            }
            let starting_revision = cx.update(|_, cx| {
                cx.global::<PaintProbe>()
                    .grid(stream_grid)
                    .unwrap()
                    .content_revision
            })?;
            let starting_bytes = self.server.received_bytes();
            let started = Instant::now();
            let mut keys = Vec::new();
            let mut switches = Vec::new();
            let mut resizes = Vec::new();
            for index in 0..SAMPLES {
                let forward = index % 2 == 0;
                keys.push(type_key(cx, input_grid, forward).await?);
                resizes.push(resize_split(cx, input_grid_and_stream, forward).await?);
                switches.push(switch_tab(cx, ssh_grid, "ctrl-pagedown").await?);
                switches.push(switch_tab(cx, input_grid, "ctrl-pageup").await?);
            }
            let elapsed = started.elapsed();
            let ending_bytes = self.server.received_bytes();
            if output {
                std::fs::remove_file(&gate)?;
                let revision = cx.update(|_, cx| {
                    cx.global::<PaintProbe>()
                        .grid(stream_grid)
                        .unwrap()
                        .content_revision
                })?;
                ensure!(
                    revision > starting_revision + 1,
                    "{label}: stream did not keep advancing"
                );
            }
            if transfer {
                ensure!(
                    starting_bytes < ending_bytes && ending_bytes < UPLOAD_BYTES,
                    "{label}: upload did not span the samples ({starting_bytes} to {ending_bytes} bytes)"
                );
                until(cx, "SFTP upload completed", |_, cx| {
                    (benchmark_transfer_state(browser.read(cx)) == Some("Completed")).then_some(())
                })
                .await?;
                let bytes = self
                    .server
                    .take_upload()
                    .context("missing committed upload")?;
                ensure!(
                    bytes.len() == UPLOAD_BYTES && bytes.iter().all(|&byte| byte == UPLOAD_BYTE),
                    "{label}: uploaded contents differ from source"
                );
            }
            println!(
                "\n{label} ({elapsed:.2?}, {:.2} MiB uploaded during samples)",
                (ending_bytes - starting_bytes) as f64 / (1024.0 * 1024.0)
            );
            report("key echo", &mut keys);
            report("tab switch", &mut switches);
            report("split resize", &mut resizes);
            let timings = cx.update(|_, cx| cx.global::<PaintProbe>().resizes.take())?;
            report_resize_stages(&timings);
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct PaintedGrid {
    bounds: Bounds<Pixels>,
    columns: usize,
    cursor: Option<(usize, usize, crate::terminal_core::CursorShape)>,
    content_revision: u64,
}

#[derive(Default)]
struct PaintProbe {
    grids: RefCell<HashMap<EntityId, PaintedGrid>>,
    pending: RefCell<Option<Sample>>,
    resizes: RefCell<Vec<[Duration; 6]>>,
}

impl Global for PaintProbe {}

impl PaintProbe {
    fn grid(&self, id: EntityId) -> Option<PaintedGrid> {
        self.grids.borrow().get(&id).copied()
    }
}

struct Sample {
    grid: EntityId,
    expected: Expected,
    started: Instant,
    done: async_channel::Sender<Duration>,
    resize: Option<ResizeTrace>,
}

enum Expected {
    Echo {
        row: usize,
        col: usize,
        character: char,
        cursor: usize,
    },
    Tab,
    Resize {
        from: Pixels,
        delta: Pixels,
    },
}

#[derive(Clone)]
pub(crate) struct ResizeTrace {
    size: Size,
    layout: Instant,
    times: Arc<Mutex<ResizeTimes>>,
}

#[derive(Default)]
struct ResizeTimes {
    worker: Option<(Instant, Instant)>,
    snapshot: Option<(Instant, Instant)>,
}

impl ResizeTrace {
    pub(crate) fn resize_finished(&self, started: Instant) {
        self.times.lock().unwrap().worker = Some((started, Instant::now()));
    }

    pub(crate) fn snapshot_finished(&self, queued: Instant, view: &Viewport) {
        if (view.columns, view.rows)
            == (usize::from(self.size.columns), usize::from(self.size.rows))
        {
            self.times
                .lock()
                .unwrap()
                .snapshot
                .get_or_insert((queued, Instant::now()));
        }
    }

    fn stages(&self, dispatch: Instant, paint: Instant) -> Option<[Duration; 6]> {
        let times = self.times.lock().unwrap();
        let (worker, resized) = times.worker?;
        let (queued, ready) = times.snapshot?;
        Some([
            self.layout - dispatch,
            worker - self.layout,
            resized - worker,
            queued.saturating_duration_since(resized),
            ready - queued,
            paint - ready,
        ])
    }
}

pub(crate) fn trace_resize(
    id: EntityId,
    width: Pixels,
    size: Size,
    cx: &App,
) -> Option<ResizeTrace> {
    let probe = cx.try_global::<PaintProbe>()?;
    let mut pending = probe.pending.borrow_mut();
    let sample = pending.as_mut().filter(|sample| sample.grid == id)?;
    if let Expected::Resize { from, delta } = sample.expected
        && (width - from - delta).abs() <= px(6.)
    {
        return Some(
            sample
                .resize
                .insert(ResizeTrace {
                    size,
                    layout: Instant::now(),
                    times: Arc::default(),
                })
                .clone(),
        );
    }
    None
}

pub(crate) fn trace_snapshot(id: EntityId, cx: &App) -> Option<(ResizeTrace, Instant)> {
    let probe = cx.try_global::<PaintProbe>()?;
    let pending = probe.pending.borrow();
    let sample = pending.as_ref().filter(|sample| sample.grid == id)?;
    Some((sample.resize.clone()?, Instant::now()))
}

pub(crate) fn observe_paint(id: EntityId, frame: &Frame, cx: &App) {
    let Some(probe) = cx.try_global::<PaintProbe>() else {
        return;
    };
    let Some((view, bounds)) = frame.viewport.zip(frame.bounds) else {
        return;
    };
    if view.ended {
        probe.grids.borrow_mut().remove(&id);
        return;
    }
    probe.grids.borrow_mut().insert(
        id,
        PaintedGrid {
            bounds,
            columns: view.columns,
            cursor: view.cursor,
            content_revision: view.content_revision,
        },
    );
    let mut pending = probe.pending.borrow_mut();
    let Some(sample) = pending.as_ref().filter(|sample| sample.grid == id) else {
        return;
    };
    let reached = match sample.expected {
        Expected::Echo {
            row,
            col,
            character,
            cursor,
        } => {
            view.cursor.is_some_and(|(r, c, _)| r == row && c == cursor)
                && frame
                    .cells
                    .get(row * view.columns + col)
                    .is_some_and(|cell| cell.character == character)
        }
        Expected::Tab => true,
        Expected::Resize { from, delta } => {
            let width = bounds.size.width;
            let fitted_columns = ((width / frame.typography.cell.width) as u16).clamp(2, 500);
            (width - from - delta).abs() <= px(6.) && view.columns == usize::from(fitted_columns)
        }
    };
    if reached {
        let painted = Instant::now();
        if let Some(stages) = sample
            .resize
            .as_ref()
            .and_then(|trace| trace.stages(sample.started, painted))
        {
            probe.resizes.borrow_mut().push(stages);
        }
        let _ = sample.done.try_send(painted - sample.started);
        pending.take();
    }
}

async fn until<T>(
    cx: &mut AsyncWindowContext,
    description: &str,
    mut condition: impl FnMut(&mut Window, &mut App) -> Option<T>,
) -> Result<T> {
    let deadline = Instant::now() + Duration::from_secs(45);
    loop {
        if let Some(result) = cx.update(&mut condition)? {
            return Ok(result);
        }
        ensure!(
            Instant::now() < deadline,
            "Timed out waiting for {description}"
        );
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
}

async fn measure<Dispatch>(
    cx: &mut AsyncWindowContext,
    grid: EntityId,
    name: &str,
    prepare: impl FnOnce(&PaintProbe) -> Result<(Expected, Dispatch)>,
) -> Result<Duration>
where
    Dispatch: FnOnce(&mut Window, &mut App),
{
    let (done, ready) = async_channel::bounded(1);
    cx.update(|window, cx| {
        let probe = cx.global::<PaintProbe>();
        let (expected, dispatch) = prepare(probe)?;
        probe.pending.replace(Some(Sample {
            grid,
            expected,
            started: Instant::now(),
            done,
            resize: None,
        }));
        dispatch(window, cx);
        Ok::<_, anyhow::Error>(())
    })??;
    tokio::select! {
        result = ready.recv() => Ok(result?),
        _ = cx.background_executor().timer(Duration::from_secs(3)) => bail!("No matching paint for {name}"),
    }
}

fn press(key: &'static str, character: Option<&str>, window: &mut Window, cx: &mut App) {
    let mut keystroke = Keystroke::parse(key).expect("fixture keystroke");
    keystroke.key_char = character.map(str::to_owned);
    window.dispatch_event(
        PlatformInput::KeyDown(KeyDownEvent {
            keystroke,
            is_held: false,
            prefer_character_input: false,
        }),
        cx,
    );
}

async fn type_key(cx: &mut AsyncWindowContext, grid: EntityId, insert: bool) -> Result<Duration> {
    measure(cx, grid, "local key echo", |probe| {
        let viewport = probe.grid(grid).context("input pane did not paint")?;
        let (row, col, _) = viewport.cursor.context("no input cursor")?;
        let (col, character, cursor) = if insert {
            (col, 'x', col + 1)
        } else {
            let col = col
                .checked_sub(1)
                .context("cannot erase at the first column")?;
            (col, ' ', col)
        };
        ensure!(
            cursor < viewport.columns,
            "fixture typed past the right edge"
        );
        Ok((
            Expected::Echo {
                row,
                col,
                character,
                cursor,
            },
            move |window: &mut Window, cx: &mut App| {
                if insert {
                    press("x", Some("x"), window, cx)
                } else {
                    press("backspace", None, window, cx)
                }
            },
        ))
    })
    .await
}

async fn switch_tab(
    cx: &mut AsyncWindowContext,
    grid: EntityId,
    shortcut: &'static str,
) -> Result<Duration> {
    measure(cx, grid, shortcut, |_| {
        Ok((Expected::Tab, |window: &mut Window, cx: &mut App| {
            press(shortcut, None, window, cx)
        }))
    })
    .await
}

async fn resize_split(
    cx: &mut AsyncWindowContext,
    [left, right]: [EntityId; 2],
    grow: bool,
) -> Result<Duration> {
    measure(cx, left, "split resize", |probe| {
        let left = probe.grid(left).context("left pane did not paint")?.bounds;
        let right = probe
            .grid(right)
            .context("right pane did not paint")?
            .bounds;
        let start = point((left.right() + right.left()) * 0.5, left.center().y);
        let delta = if grow { px(52.) } else { px(-52.) };
        Ok((
            Expected::Resize {
                from: left.size.width,
                delta,
            },
            move |window: &mut Window, cx: &mut App| {
                drag_divider(start, point(delta, px(0.)), window, cx);
            },
        ))
    })
    .await
}

fn report(name: &str, samples: &mut [Duration]) {
    samples.sort_unstable();
    let percentile =
        |p: usize| samples[(samples.len() * p).div_ceil(100) - 1].as_secs_f64() * 1000.0;
    println!(
        "{name:<12} n={:<3} p50={:>6.2} ms  p95={:>6.2} ms  max={:>6.2} ms",
        samples.len(),
        percentile(50),
        percentile(95),
        percentile(100)
    );
}

fn report_resize_stages(timings: &[[Duration; 6]]) {
    if timings.is_empty() {
        return;
    }
    for (index, name) in [
        "drag to layout",
        "resize worker queue",
        "PTY and grid resize",
        "resize to snapshot queue",
        "snapshot queue and work",
        "snapshot ready to paint",
    ]
    .into_iter()
    .enumerate()
    {
        let mut samples: Vec<_> = timings.iter().map(|sample| sample[index]).collect();
        report(name, &mut samples);
    }
}
