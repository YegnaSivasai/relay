//! Rendered menu and toolbar measurements for the Windows workspace smoke test.
use crate::*;
use std::cell::Cell;

#[derive(Default)]
struct MenuProbe {
    popup: Cell<Option<Bounds<Pixels>>>,
    item_width: Cell<Option<Pixels>>,
}

impl Global for MenuProbe {}

fn inside_window(rect: Bounds<Pixels>, viewport: Size<Pixels>) -> bool {
    rect.size.width > px(0.)
        && rect.size.height > px(0.)
        && rect.left() >= -px(1.)
        && rect.top() >= -px(1.)
        && rect.right() <= viewport.width + px(1.)
        && rect.bottom() <= viewport.height + px(1.)
}

pub(crate) fn check_controls(
    controls: &[Bounds<Pixels>],
    labels: &[&str],
    viewport: Size<Pixels>,
) -> anyhow::Result<()> {
    anyhow::ensure!(
        controls.len() == labels.len(),
        "Expected {labels:?} at {viewport:?}, got {controls:?}"
    );
    for (index, rect) in controls.iter().enumerate() {
        anyhow::ensure!(
            inside_window(*rect, viewport),
            "{} clipped at {viewport:?}: {rect:?}",
            labels[index]
        );
        // Wrapping is fine. Compare every pair, including non-adjacent controls
        // that might have wrapped onto the same line.
        for (other, previous) in controls[..index].iter().enumerate() {
            anyhow::ensure!(
                !rect.intersects(previous),
                "{} overlaps {} at {viewport:?}: {rect:?} vs {previous:?}",
                labels[index],
                labels[other]
            );
        }
    }
    Ok(())
}

pub(crate) fn menu_item(label: &str, cx: &App) -> PopupMenuItem {
    if !cx.has_global::<MenuProbe>() {
        return PopupMenuItem::new(label.to_owned());
    }
    // Measure the available content width inside the opened popup, excluding
    // the menu's own padding and icon gutter.
    let title = label.to_owned();
    PopupMenuItem::element(move |_, _| {
        div()
            .flex_1()
            .child(div().w_full().child(title.clone()))
            .on_children_prepainted(|bounds, window, cx| {
                // The scrollable menu clips its children to the actual popup
                // viewport. Offscreen rows may extend beyond that viewport.
                cx.global::<MenuProbe>()
                    .popup
                    .set(Some(window.content_mask().bounds));
                if let Some(item) = bounds.first() {
                    cx.global::<MenuProbe>()
                        .item_width
                        .set(Some(item.size.width));
                }
            })
    })
    .accessibility_label(label.to_owned())
}

pub(crate) async fn open_and_measure(
    label: &str,
    trigger: Point<Pixels>,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<(Bounds<Pixels>, Pixels)> {
    cx.update(|window, cx| {
        cx.set_global(MenuProbe::default());
        crate::workspace_smoke::click_kubernetes_control(trigger, window, cx);
    })?;
    crate::workspace_smoke::painted(cx).await?;
    let geometry = cx.update(|window, cx| {
        let probe = cx.global::<MenuProbe>();
        let viewport = window.viewport_size();
        let popup = probe
            .popup
            .get()
            .ok_or_else(|| anyhow::anyhow!("{label} menu did not open at {viewport:?}"))?;
        let width = probe
            .item_width
            .get()
            .ok_or_else(|| anyhow::anyhow!("Missing {label} menu label"))?;
        anyhow::ensure!(
            inside_window(popup, viewport) && width > px(0.) && width <= popup.size.width + px(1.),
            "{label} dropdown {popup:?} with content width {width:?} is clipped at {viewport:?}"
        );
        Ok::<_, anyhow::Error>((popup, width))
    })??;
    connections_smoke::press(cx, &["escape"]).await?;
    crate::workspace_smoke::painted(cx).await?;
    cx.update(|_, cx| {
        cx.remove_global::<MenuProbe>();
    })?;
    Ok(geometry)
}
