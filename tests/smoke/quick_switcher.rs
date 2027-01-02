use super::*;
use anyhow::Context as _;

#[derive(Default)]
struct Probe(RefCell<Option<WeakEntity<ListState<Switcher>>>>);

impl Global for Probe {}

pub(super) fn track(list: &Entity<ListState<Switcher>>, cx: &App) {
    if let Some(probe) = cx.try_global::<Probe>() {
        probe.0.replace(Some(list.downgrade()));
    }
}

async fn open(cx: &mut AsyncWindowContext) -> anyhow::Result<()> {
    connections_smoke::press(cx, &["ctrl-shift-k"]).await?;
    workspace_smoke::painted(cx).await?;
    cx.update(|window, cx| {
        anyhow::ensure!(
            list(cx)?.focus_handle(cx).is_focused(window),
            "Quick switcher search did not take focus"
        );
        Ok(())
    })?
}

fn list(cx: &App) -> anyhow::Result<Entity<ListState<Switcher>>> {
    cx.global::<Probe>()
        .0
        .borrow()
        .as_ref()
        .and_then(WeakEntity::upgrade)
        .context("Quick switcher did not open")
}

async fn search(cx: &mut AsyncWindowContext, query: &str) -> anyhow::Result<()> {
    cx.update(|window, cx| {
        list(cx)?.update(cx, |list, cx| list.set_query(query, window, cx));
        Ok::<_, anyhow::Error>(())
    })??;
    workspace_smoke::painted(cx).await
}

pub(crate) async fn verify(
    workspace: &Entity<Workspace>,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<()> {
    let (original, original_focus) = cx.update(|window, cx| {
        cx.set_global(Probe::default());
        let view = workspace.read(cx);
        (view.tabs[view.active].id(), window.focused(cx))
    })?;

    open(cx).await?;
    connections_smoke::press(cx, &["escape"]).await?;
    anyhow::ensure!(
        cx.update(
            |window, cx| !window.has_active_dialog(cx) && window.focused(cx) == original_focus
        )?,
        "Quick switcher did not restore terminal focus on Escape"
    );

    open(cx).await?;
    search(cx, "open settings").await?;
    connections_smoke::press(cx, &["enter"]).await?;
    anyhow::ensure!(
        cx.update(|window, cx| window.has_active_dialog(cx))?,
        "Enter dismissed the switcher with no results"
    );
    connections_smoke::press(cx, &["escape"]).await?;
    cx.update(|window, cx| workspace.update(cx, |view, cx| view.open_settings(window, cx)))?;
    workspace_smoke::painted(cx).await?;
    open(cx).await?;
    search(cx, "open command library").await?;
    cx.update(|_, cx| crate::panel_layout::begin(cx))?;
    connections_smoke::press(cx, &["enter"]).await?;
    workspace_smoke::painted(cx).await?;
    cx.update(|_, cx| {
        crate::panel_layout::require(
            cx,
            crate::panel_layout::Part::SettingsPage("Command library"),
        )
    })??;
    anyhow::ensure!(
        cx.update(|window, cx| !window.has_active_dialog(cx))?,
        "Command library missing from Settings switcher"
    );
    open(cx).await?;
    search(cx, "tab").await?;
    let position = cx.update(|_, cx| {
        let list = list(cx)?;
        let state = list.read(cx).delegate();
        state.matches.iter().position(|&index| matches!(state.entries[index].destination, Destination::Tab(id) if id == original))

            .context("The original tab did not appear in the switcher")
    })??;
    let mut keys = vec!["down"; position];
    keys.push("enter");
    connections_smoke::press(cx, &keys).await?;
    workspace_smoke::painted(cx).await?;
    cx.update(|window, cx| {
        let state = workspace.read(cx);
        anyhow::ensure!(
            state.tabs[state.active].id() == original && !window.has_active_dialog(cx),
            "Quick switcher arrow navigation did not activate the original tab"
        );
        Ok::<_, anyhow::Error>(())
    })??;

    let (tabs, active) = cx.update(|window, cx| {
        workspace.update(cx, |workspace, cx| {
            let tabs = std::mem::take(&mut workspace.tabs);
            let active = std::mem::take(&mut workspace.active);
            workspace.focus_active(window, cx);
            cx.notify();
            (tabs, active)
        })
    })?;
    open(cx).await?;
    connections_smoke::press(cx, &["escape"]).await?;
    cx.update(|window, cx| {
        workspace.update(cx, |workspace, cx| {
            workspace.tabs = tabs;
            workspace.active = active;
            workspace.reveal_active_tab();
            workspace.focus_active(window, cx);
            if let Some(index) = workspace
                .tabs
                .iter()
                .position(|tab| matches!(tab, WorkspaceTab::Settings(_)))
            {
                workspace.close_tab(index, window, cx);
            }
        });
        cx.remove_global::<Probe>();
    })?;
    println!("GPUI Quick switcher searched open tabs with keyboard navigation");
    Ok(())
}
