//! Measure actual port-forward controls with cached discovery results, without
//! opening a listener, refreshing kubectl, or choosing a menu entry.
use super::*;
use crate::workspace_smoke::{painted, resize_and_paint};

const LABELS: [&str; 10] = [
    "Context",
    "Context input",
    "Namespace",
    "Namespace input",
    "Service",
    "Resource input",
    "Local port",
    "Destination port input",
    "Destination port",
    "Start",
];

fn seed(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    let manager = workspace
        .kube_forwards
        .as_ref()
        .expect("Kubernetes forwarding tab is open");
    for (field, value) in [
        (&manager.context, "fixture-a"),
        (&manager.namespace, "default"),
        (&manager.destination, "service/fixture-web"),
        (&manager.remote, "8080"),
    ] {
        field.update(cx, |input, cx| input.set_value(value, window, cx));
    }
    let picker = Picker {
        namespaces: Choices {
            scope: workspace.forward_scope(manager, false, cx),
            result: Some(Ok(vec![Resource {
                name: "default".into(),
                ports: Vec::new(),
            }])),
            task: None,
        },
        services: Choices {
            scope: workspace.forward_scope(manager, true, cx),
            result: Some(Ok(vec![Resource {
                name: "fixture-web".into(),
                ports: vec![8080, 8443, 9090],
            }])),
            task: None,
        },
    };
    workspace.kube_forwards.as_mut().unwrap().picker = picker;
    cx.notify();
}

fn controls(viewport: Size<Pixels>, cx: &App) -> anyhow::Result<[Bounds<Pixels>; 10]> {
    let controls = panel_layout::forward_controls(cx)?;
    dropdown_smoke::check_controls(&controls, &LABELS, viewport)?;
    Ok(controls)
}

async fn verify_width(cx: &mut AsyncWindowContext, target: Size<Pixels>) -> anyhow::Result<()> {
    cx.update(|window, cx| {
        panel_layout::begin(cx);
        window.refresh();
    })?;
    resize_and_paint(cx, target).await?;
    for index in [0, 2, 4, 8] {
        let trigger = cx.update(|window, cx| {
            let fields = controls(window.viewport_size(), cx)?;
            Ok::<_, anyhow::Error>(fields[index].center())
        })??;
        dropdown_smoke::open_and_measure(LABELS[index], trigger, cx).await?;
    }
    cx.update(|window, cx| controls(window.viewport_size(), cx))??;
    Ok(())
}

pub(crate) async fn verify(
    workspace: &Entity<Workspace>,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<()> {
    let (original, contexts, picker, inputs, focus) = cx.update(|window, cx| {
        let original = window.viewport_size();
        let focus = window.focused(cx);
        workspace.update(cx, |view, cx| {
            let contexts = view
                .kubernetes_contexts
                .replace(Ok(vec!["fixture-a".to_owned(), "fixture-b".to_owned()]));
            let manager = view
                .kube_forwards
                .as_mut()
                .expect("Kubernetes forwarding tab is open");
            let picker = std::mem::take(&mut manager.picker);
            let inputs = [
                &manager.context,
                &manager.namespace,
                &manager.destination,
                &manager.remote,
            ]
            .map(|input| (input.clone(), input.read(cx).value().to_string()));
            seed(view, window, cx);
            (original, contexts, picker, inputs, focus)
        })
    })?;
    let result = async {
        verify_width(cx, size(px(620.), original.height)).await?;
        verify_width(cx, original).await
    }
    .await;
    cx.update(|window, cx| {
        workspace.update(cx, |view, cx| {
            view.kubernetes_contexts = contexts;
            for (field, value) in inputs {
                field.update(cx, |input, cx| input.set_value(value, window, cx));
            }
            view.kube_forwards.as_mut().unwrap().picker = picker;
            if let Some(handle) = focus {
                handle.focus(window, cx);
            }
            cx.notify();
        });
    })?;
    painted(cx).await?;
    result?;
    println!(
        "GPUI narrow Kubernetes forwarding dropdowns fit the window without overlapping controls"
    );
    Ok(())
}
