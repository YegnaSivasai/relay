use super::*;
use crate::{DockPlacement, Workspace, WorkspaceTab, terminal_target, workspace_smoke};
use anyhow::Context as _;
use std::collections::HashMap;

#[derive(Default)]
struct Probe {
    menus: RefCell<HashMap<EntityId, Point<Pixels>>>,
    focus: RefCell<HashMap<EntityId, bool>>,
}

impl Global for Probe {}

pub(super) fn track_menu(element: Div, terminal: EntityId, cx: &App) -> Div {
    if !cx.has_global::<Probe>() {
        return element;
    }
    element.on_children_prepainted(move |bounds, _, cx| {
        if let Some(probe) = cx.try_global::<Probe>()
            && let Some(button) = bounds.first()
        {
            probe.menus.borrow_mut().insert(terminal, button.center());
        }
    })
}

pub(crate) fn record_focus(terminal: EntityId, focused: bool, cx: &App) {
    if let Some(probe) = cx.try_global::<Probe>() {
        probe.focus.borrow_mut().insert(terminal, focused);
    }
}

fn active_pane(
    workspace: &Workspace,
    window: &Window,
    cx: &App,
) -> anyhow::Result<Entity<TerminalView>> {
    let WorkspaceTab::Terminal(tab) = &workspace.tabs[workspace.active] else {
        anyhow::bail!("Pane actions fixture needs a terminal tab");
    };
    let dock = tab.dock.read(cx);
    let (_, id, _) =
        terminal_target(dock, window, cx, tab.last_focus.as_ref()).context("No pane has focus")?;
    dock.panel(id)
        .and_then(|panel| panel.view().downcast::<TerminalView>().ok())
        .context("Missing pane")
}

async fn click_menu(
    terminal: &Entity<TerminalView>,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<()> {
    workspace_smoke::painted(cx).await?;
    cx.update(|window, cx| {
        let position = cx
            .global::<Probe>()
            .menus
            .borrow()
            .get(&terminal.entity_id())
            .copied()
            .context("Missing pane actions button")?;
        window.dispatch_event(
            PlatformInput::MouseDown(MouseDownEvent {
                position,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
        window.dispatch_event(
            PlatformInput::MouseUp(MouseUpEvent {
                position,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
        Ok(())
    })?
}

fn expect_focus(
    left: &Entity<TerminalView>,
    right: &Entity<TerminalView>,
    right_focused: bool,
    cx: &App,
) -> anyhow::Result<()> {
    let marks = cx.global::<Probe>().focus.borrow();
    anyhow::ensure!(
        marks.get(&left.entity_id()) == Some(&!right_focused)
            && marks.get(&right.entity_id()) == Some(&right_focused),
        "The focus marker did not follow the target pane"
    );
    Ok(())
}

pub(crate) async fn verify(
    workspace: &Entity<Workspace>,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<()> {
    use crate::connections_smoke::press;

    let (left, right) = cx.update(|window, cx| {
        cx.set_global(Probe::default());
        let left = active_pane(workspace.read(cx), window, cx)?;
        workspace.update(cx, |view, cx| {
            view.open_default_profile(Some(crate::Placement::Right), window, cx)
        });
        let right = active_pane(workspace.read(cx), window, cx)?;
        left.focus_handle(cx).focus(window, cx);
        Ok::<_, anyhow::Error>((left, right))
    })??;
    workspace_smoke::painted(cx).await?;
    cx.update(|_, cx| expect_focus(&left, &right, false, cx))??;

    click_menu(&right, cx).await?;
    workspace_smoke::painted(cx).await?;
    cx.update(|_, cx| {
        anyhow::ensure!(
            right.read(cx).pane_menu_open,
            "Pane actions menu could not open"
        );
        expect_focus(&left, &right, true, cx)
    })??;
    press(cx, &["down", "down", "down", "enter"]).await?;
    workspace_smoke::painted(cx).await?;
    cx.update(|window, cx| {
        anyhow::ensure!(
            right.read(cx).search_open
                && right.read(cx).search.focus_handle(cx).is_focused(window)
                && active_pane(workspace.read(cx), window, cx)?.entity_id() == right.entity_id(),
            "Find did not target the pane that opened the menu"
        );
        expect_focus(&left, &right, true, cx)
    })??;
    press(cx, &["escape"]).await?;

    cx.update(|window, cx| left.focus_handle(cx).focus(window, cx))?;
    click_menu(&right, cx).await?;
    press(cx, &["down", "down", "enter"]).await?;
    workspace_smoke::painted(cx).await?;
    let new_pane = cx.update(|window, cx| {
        let new_pane = active_pane(workspace.read(cx), window, cx)?;
        let probe = cx.global::<Probe>().menus.borrow();
        let from = probe
            .get(&right.entity_id())
            .context("Missing right pane")?;
        let to = probe
            .get(&new_pane.entity_id())
            .context("Missing split pane")?;
        anyhow::ensure!(
            (from.x - to.x).abs() <= px(1.) && to.y > from.y,
            "Split down did not act on the menu's pane"
        );
        Ok::<_, anyhow::Error>(new_pane)
    })??;
    cx.update(|window, cx| {
        workspace.update(cx, |view, cx| view.close_pane(window, cx));
        left.focus_handle(cx).focus(window, cx);
    })?;
    drop(new_pane);

    click_menu(&right, cx).await?;
    press(
        cx,
        &[
            "down", "down", "down", "down", "down", "down", "down", "enter",
        ],
    )
    .await?;
    workspace_smoke::painted(cx).await?;
    cx.update(|window, cx| {
        let view = workspace.read(cx);
        let count = view.tabs[view.active]
            .terminal()
            .and_then(|tab| tab.dock.read(cx).layout(DockPlacement::Center))
            .map_or(0, |layout| layout.panels().count());
        anyhow::ensure!(
            count == 1 && active_pane(view, window, cx)?.entity_id() == left.entity_id(),
            "Close pane affected a different terminal"
        );
        cx.remove_global::<Probe>();
        Ok::<_, anyhow::Error>(())
    })??;
    println!("GPUI pane actions followed the menu's pane and kept keyboard focus visible");
    Ok(())
}
