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
    const FIXTURE_ID: &str = "quick-switcher-fixture";
    let (original, original_focus) = cx.update(|window, cx| {
        cx.set_global(Probe::default());
        let mut profile = Profiles::default().default_profile().clone();
        profile.id = FIXTURE_ID.into();
        profile.name = "Switcher test server".into();
        let mut ssh = profiles::SshProfile::password_login(
            "127.0.0.1".into(),
            "switcher-fixture".into(),
            22,
            String::new(),
        );
        // Confirm that a saved connection takes the normal EC2 prompt path without connecting.
        ssh.ec2_key_pair = true;
        profile.transport = Transport::Ssh(ssh);
        workspace.update(cx, |workspace, cx| {
            workspace.saved_logins.profiles.push(profile);
            (workspace.tabs[workspace.active].id(), window.focused(cx))
        })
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
    search(cx, "zzzz-no-switcher-match").await?;
    connections_smoke::press(cx, &["enter"]).await?;
    anyhow::ensure!(
        cx.update(|window, cx| window.has_active_dialog(cx))?,
        "Enter dismissed the switcher with no results"
    );
    search(cx, "open settings").await?;
    connections_smoke::press(cx, &["enter"]).await?;
    workspace_smoke::painted(cx).await?;
    cx.update(|window, cx| {
        let dialog_open = window.has_active_dialog(cx);
        let state = workspace.read(cx);
        anyhow::ensure!(
            !dialog_open
                && matches!(
                    state.tabs.get(state.active),
                    Some(WorkspaceTab::Settings(_))
                ),
            "Quick switcher did not run the Settings action after an empty search"
        );
        Ok::<_, anyhow::Error>(())
    })??;

    open(cx).await?;
    search(cx, "tab").await?;
    let position = cx.update(|_, cx| {
        let list = list(cx)?;
        let state = list.read(cx).delegate();
        state.matches.iter().position(|&index| matches!(state.entries[index].destination, Destination::Tab(id) if id == original))
            .filter(|&position| position > 0)
            .context("The original tab did not appear after the New tab action")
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

    open(cx).await?;
    search(cx, "default 127.0.0.1").await?;
    connections_smoke::press(cx, &["enter"]).await?;
    workspace_smoke::painted(cx).await?;
    cx.update(|window, cx| {
        anyhow::ensure!(
            window.has_active_dialog(cx)
                && !list(cx).is_ok_and(|list| list.focus_handle(cx).is_focused(window)),
            "Saved connection did not replace the quick switcher with its EC2 prompt"
        );
        Ok::<_, anyhow::Error>(())
    })??;
    connections_smoke::press(cx, &["escape"]).await?;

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
            workspace
                .saved_logins
                .profiles
                .retain(|profile| profile.id != FIXTURE_ID);
        });
        cx.remove_global::<Probe>();
    })?;
    println!(
        "GPUI Quick switcher searched tabs, saved connections, and actions with keyboard navigation"
    );
    Ok(())
}
