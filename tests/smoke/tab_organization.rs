use super::*;
use anyhow::Context as _;
use terminal_view::SshTabState;

pub(crate) async fn verify(
    workspace: &Entity<Workspace>,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<()> {
    let (original, fixture) = cx.update(|window, cx| {
        workspace.update(cx, |workspace, cx| {
            let original = workspace.tabs[workspace.active].id();
            let mut profile = Profiles::default().default_profile().clone();
            profile.id = "tab-organization-ssh-fixture".into();
            profile.name = "SSH fixture".into();
            let mut ssh = profiles::SshProfile::password_login(
                "127.0.0.1".into(),
                "fixture".into(),
                22,
                String::new(),
            );
            // An unresolved jump fails before opening a network connection.
            ssh.jump_hosts.push("missing-organization-fixture".into());
            profile.transport = Transport::Ssh(ssh);
            workspace.new_tab(profile, false, window, cx);
            let fixture = workspace.tabs[workspace.active].id();
            anyhow::ensure!(
                workspace.tabs[workspace.active]
                    .terminal()
                    .and_then(|tab| tab.ssh_state(cx))
                    == Some(SshTabState::Connecting)
            );
            workspace.set_tab_title(fixture, "Custom SSH fixture", cx);
            let original_index = workspace
                .tabs
                .iter()
                .position(|tab| tab.id() == original)
                .unwrap();
            workspace.select_tab(original_index, window, cx);
            Ok::<_, anyhow::Error>((original, fixture))
        })
    })??;

    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        workspace_smoke::painted(cx).await?;
        let state = cx.update(|_, cx| {
            workspace
                .read(cx)
                .tabs
                .iter()
                .find(|tab| tab.id() == fixture)
                .and_then(WorkspaceTab::terminal)
                .and_then(|tab| tab.ssh_state(cx))
        })?;
        if state == Some(SshTabState::Disconnected) {
            break;
        }
        anyhow::ensure!(
            Instant::now() < deadline,
            "Inactive SSH tab did not report its failed connection"
        );
    }

    right_click_tab(workspace, fixture, cx).await?;
    connections_smoke::press(cx, &["down", "enter"]).await?;
    workspace_smoke::painted(cx).await?;
    cx.update(|_, cx| {
        let workspace = workspace.read(cx);
        let pinned = workspace
            .pinned_tab_scroll
            .bounds_for_item(0)
            .context("Pinned strip did not paint")?;
        let regular = workspace
            .tab_scroll
            .bounds_for_item(0)
            .context("Regular strip did not paint")?;
        anyhow::ensure!(
            workspace.tabs[0].id() == fixture
                && workspace.tabs[0].is_pinned()
                && workspace.tabs[workspace.active].id() == original
                && pinned.right() <= regular.left() + px(1.),
            "Pin tab did not move the inactive tab to its own strip"
        );
        Ok::<_, anyhow::Error>(())
    })??;

    right_click_tab(workspace, fixture, cx).await?;
    connections_smoke::press(cx, &["down", "down", "enter"]).await?;
    workspace_smoke::painted(cx).await?;
    anyhow::ensure!(
        cx.update(|window, cx| window.has_active_dialog(cx))?,
        "Rename tab did not open its dialog"
    );
    connections_smoke::press(cx, &["ctrl-a", "backspace", "enter"]).await?;
    workspace_smoke::painted(cx).await?;
    cx.update(|window, cx| {
        let dialog_open = window.has_active_dialog(cx);
        workspace.update(cx, |workspace, cx| {
            anyhow::ensure!(
                !dialog_open && workspace.tabs[0].title() == "SSH fixture",
                "Saving a blank tab name did not restore the profile name"
            );
            workspace.close_tab(0, window, cx);
            Ok::<_, anyhow::Error>(())
        })
    })??;
    println!(
        "GPUI tab menu pinned an inactive SSH session, renamed it, and showed the failed connection"
    );
    Ok(())
}

async fn right_click_tab(
    workspace: &Entity<Workspace>,
    id: EntityId,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<()> {
    cx.update(|window, cx| {
        let workspace = workspace.read(cx);
        let index = workspace
            .tabs
            .iter()
            .position(|tab| tab.id() == id)
            .context("Fixture is missing its tab")?;
        let (scroll, slot) = workspace.tab_scroll_slot(index);
        let bounds = scroll
            .bounds_for_item(slot)
            .context("Fixture tab was not painted")?;
        let position = bounds.center() + scroll.offset();
        window.dispatch_event(
            PlatformInput::MouseDown(MouseDownEvent {
                position,
                button: MouseButton::Right,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
        window.dispatch_event(
            PlatformInput::MouseUp(MouseUpEvent {
                position,
                button: MouseButton::Right,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
        Ok(())
    })?
}
