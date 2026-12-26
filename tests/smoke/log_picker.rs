//! Live logs uses one fixture pod with many containers and no kubectl processes.
use super::*;
use crate::dropdown_smoke;
use crate::workspace_smoke::{painted, resize_and_paint};

#[derive(Default)]
struct PickerProbe {
    controls: std::cell::RefCell<Vec<Bounds<Pixels>>>,
}

impl Global for PickerProbe {}

pub(super) fn track_toolbar(bar: Div, cx: &App) -> Div {
    if !cx.has_global::<PickerProbe>() {
        return bar;
    }
    bar.on_children_prepainted(|bounds, _, cx| {
        cx.global::<PickerProbe>().controls.replace(bounds);
    })
}

fn check_controls(
    controls: &[Bounds<Pixels>],
    visible: bool,
    viewport: Size<Pixels>,
) -> anyhow::Result<Point<Pixels>> {
    // Namespace, Find pods, Pods, optional Filter results, Close logs.
    let labels = if visible {
        &[
            "Namespace",
            "Find pods",
            "Pods",
            "Filter results",
            "Close logs",
        ][..]
    } else {
        &["Namespace", "Find pods", "Pods", "Close logs"][..]
    };
    dropdown_smoke::check_controls(controls, labels, viewport)?;
    if visible {
        anyhow::ensure!(
            controls[3].size.width >= px(180.),
            "Filter results is too narrow at {viewport:?}: {:?}",
            controls[3]
        );
    }
    let picker = controls[2];
    anyhow::ensure!(
        picker.size.width >= px(207.),
        "Pods trigger too small: {picker:?}"
    );
    Ok(picker.center())
}

async fn check_filter(
    workspace: &Entity<Workspace>,
    count: usize,
    query: &'static str,
    visible: bool,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<Point<Pixels>> {
    cx.update(|window, cx| {
        cx.set_global(PickerProbe::default());
        workspace.update(cx, |view, cx| {
            anyhow::ensure!(
                matches!(view.kubernetes_targets().as_slice(), [context] if context == "fixture-a"),
                "Expected only the synthetic log target"
            );
            let logs = view
                .kube_logs
                .as_mut()
                .ok_or_else(|| anyhow::anyhow!("Live logs closed"))?;
            let containers = (0..count)
                .map(|i| format!("worker-{i:02}"))
                .collect::<Vec<_>>()
                .join(" ");
            let row = format!("default\tfixture-pod\t{containers}\n");
            logs.pods = discovery::parse_pods("fixture-a", row.as_bytes());
            anyhow::ensure!(
                logs.pods.len() == count,
                "Invalid container fixture for {count}"
            );
            logs.errors.clear();
            logs.filter
                .update(cx, |input, cx| input.set_value(query, window, cx));
            cx.notify();
            Ok::<_, anyhow::Error>(())
        })
    })??;
    painted(cx).await?;
    cx.update(|window, cx| {
        let logs = workspace
            .read(cx)
            .kube_logs
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Live logs closed during filtering"))?;
        anyhow::ensure!(
            logs.filter.read(cx).value().as_str() == query,
            "Live logs lost query {query:?}"
        );
        let controls = cx.global::<PickerProbe>().controls.borrow();
        check_controls(&controls, visible, window.viewport_size())
            .map_err(|error| anyhow::anyhow!("{count} containers, query {query:?}: {error}"))
    })?
}

async fn check_popup(
    workspace: &Entity<Workspace>,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<()> {
    let trigger = check_filter(workspace, 11, "", true, cx).await?;
    let (popup, width) = dropdown_smoke::open_and_measure("Pods", trigger, cx).await?;
    cx.update(|window,cx| {
        let probe = cx.global::<PickerProbe>();
        let viewport = window.viewport_size();
        let expected = (viewport.width - ui::space::XL).min(px(760.));
        anyhow::ensure!(
            (popup.size.width - expected).abs() <= px(2.)
                && popup.size.height <= (viewport.height * 0.65).min(px(560.)) + px(2.)
                && width >= expected - px(80.) && width <= expected + px(1.),
            "Pods popup {popup:?} with content width {width:?} outside {viewport:?} or incorrectly sized (expected {expected:?})"
        );
        check_controls(&probe.controls.borrow(), true, viewport)?;
        Ok::<_, anyhow::Error>(())
    })??;
    Ok(())
}

pub(crate) async fn verify(
    workspace: &Entity<Workspace>,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<()> {
    // Live logs was opened by the switch test with no selected contexts.
    // Select the fixture only after opening, so no discovery job is launched.
    cx.update(|_, cx| {
        workspace.update(cx, |view, _| {
            view.kubernetes_selected.insert("fixture-a".to_owned());
        });
    })?;
    check_filter(workspace, 0, "", false, cx).await?;
    check_filter(workspace, 10, "", false, cx).await?;
    check_popup(workspace, cx).await?;
    let original = cx.update(|window, _| window.viewport_size())?;
    resize_and_paint(cx, size(px(620.), original.height)).await?;
    check_popup(workspace, cx).await?;
    check_filter(workspace, 10, "worker-03", true, cx).await?;
    check_filter(workspace, 10, "no-such-container", true, cx).await?;
    check_filter(workspace, 10, "", false, cx).await?;
    resize_and_paint(cx, original).await?;
    check_filter(workspace, 10, "", false, cx).await?;
    println!(
        "GPUI narrow Pods dropdown stayed inside the window and Filter results did not overlap"
    );
    cx.update(|_, cx| {
        workspace.update(cx, |view, cx| {
            view.kubernetes_selected.clear();
            cx.notify();
        });
        cx.remove_global::<PickerProbe>();
    })?;
    painted(cx).await?;
    println!(
        "GPUI Pods dropdown width and Filter results visibility passed at 10 and 11 containers"
    );
    Ok(())
}
