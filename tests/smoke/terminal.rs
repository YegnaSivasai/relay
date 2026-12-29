use super::*;

#[derive(Default)]
pub(crate) struct SharedTextPaint {
    output: std::cell::Cell<bool>,
    timestamp: std::cell::RefCell<Option<String>>,
    suggestion: std::cell::Cell<bool>,
}

impl Global for SharedTextPaint {}

pub(super) fn record_shared_text(text: &str, cx: &App) {
    let Some(probe) = cx.try_global::<SharedTextPaint>() else {
        return;
    };
    if text == "relaysplit" {
        probe.output.set(true);
    }
    if matches!(text.as_bytes(), [h1, h2, b':', m1, m2, b':', s1, s2]
        if [h1, h2, m1, m2, s1, s2].into_iter().all(u8::is_ascii_digit))
    {
        probe.timestamp.replace(Some(text.to_owned()));
    }
    if text == "ho relaysplit" {
        probe.suggestion.set(true);
    }
}

pub(crate) fn verify_shared_text(cx: &mut App) -> anyhow::Result<String> {
    let probe = cx.remove_global::<SharedTextPaint>();
    let timestamp = probe.timestamp.into_inner();
    anyhow::ensure!(
        probe.output.get() && timestamp.is_some() && probe.suggestion.get(),
        "Shared paint missing output={}, timestamp={}, suggestion={}",
        probe.output.get(),
        timestamp.is_some(),
        probe.suggestion.get()
    );
    timestamp.ok_or_else(|| anyhow::anyhow!("Missing painted timestamp"))
}

pub(crate) fn verify_hidden_timestamp(cx: &mut App) -> anyhow::Result<()> {
    let probe = cx.remove_global::<SharedTextPaint>();
    anyhow::ensure!(
        probe.output.get() && probe.timestamp.into_inner().is_none() && probe.suggestion.get(),
        "Turning off timestamps changed the output or suggestions, or still painted a timestamp"
    );
    Ok(())
}

fn marker_row(frame: &Frame) -> Option<usize> {
    frame
        .cells
        .chunks_exact(frame.viewport?.columns)
        .position(|row| {
            row.iter()
                .take(SMOKE_MARKER.len())
                .map(|cell| cell.character)
                .eq(SMOKE_MARKER.chars())
        })
}

pub(super) fn check_painted_marker(
    frame: &mut Frame,
    grid: &WeakEntity<TerminalGrid>,
    window: &mut Window,
) {
    if !frame.smoke_reported && marker_row(frame).is_some() {
        frame.smoke_reported = true;
        let grid = grid.clone();
        window.on_next_frame(move |window, cx| {
            // The first viewport resize can change cell indices between paint and this callback.
            let position = grid
                .read_with(cx, |grid, _| {
                    let frame = grid.frame.borrow();
                    let row = marker_row(&frame)?;
                    let origin = frame.bounds?.origin;
                    let cell = frame.typography.cell;
                    Some(point(
                        origin.x + cell.width * 0.5,
                        origin.y + cell.height * (row as f32 + 0.5),
                    ))
                })
                .ok()
                .flatten();
            let Some(position) = position else {
                eprintln!("GPUI smoke marker is no longer visible");
                cx.quit();
                return;
            };
            window.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    button: MouseButton::Left,
                    position,
                    modifiers: Modifiers::none(),
                    click_count: 2,
                    first_mouse: false,
                }),
                cx,
            );
            window.spawn(cx, async move |cx| {
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
                loop {
                    crate::workspace_smoke::painted(cx).await?;
                    let selected = cx.update(|_, cx| {
                        grid.read_with(cx, |grid, _| {
                            let frame = grid.frame.borrow();
                            frame.viewport
                                .and_then(Viewport::visible_selection)
                                .and_then(|(start, end)| frame.cells.get(start..=end))
                                .is_some_and(|cells| cells.iter().map(|cell| cell.character).eq(SMOKE_MARKER.chars()))
                        })
                    })??;
                    if selected || std::time::Instant::now() >= deadline {
                        cx.update(|_, cx| {
                            if selected {
                                println!("GPUI double-click selected the ConPTY smoke marker");
                                println!("GPUI painted the ConPTY smoke marker");
                            } else {
                                eprintln!("GPUI double-click selection did not include the ConPTY smoke marker");
                            }
                            cx.quit();
                        })?;
                        return Ok::<(), anyhow::Error>(());
                    }
                }
            }).detach_and_log_err(cx);
        });
    }
}
